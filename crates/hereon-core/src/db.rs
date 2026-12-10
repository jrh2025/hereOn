//! Hereon 本機 SQLite 儲存層：WAL 交易、FTS5 中文 Trigram 全文檢索、多媒體分離管理與加密備份。

use crate::crypto::{
    decrypt_bytes_with_password, decrypt_secret_key, decrypt_secret_with_recovery_key,
    decrypt_secret_with_security_answer, encrypt_bytes_with_password, encrypt_secret_key,
    encrypt_secret_with_recovery_key, encrypt_secret_with_security_answer, generate_recovery_key,
    generate_secret_bytes, pubkey_hex, sha256_hex, sign_comment, sign_comment_tombstone,
    sign_direct_message, sign_dm_tombstone, sign_post, sign_reaction, sign_tombstone,
    signing_key_from_bytes, verify_comment, verify_comment_tombstone, verify_direct_message,
    verify_dm_tombstone, verify_friend_accept, verify_friend_request, verify_post, verify_reaction,
    verify_tombstone,
};
use crate::error::{HereonError, Result};
use crate::models::{
    AppSettings, Circle, Comment, CommentTombstone, DirectMessage, DmTombstone, EncryptedKeyBlob,
    FilterRule, IdentityInfo, InteractionSignal, LinkItem, MediaAsset, Peer, Post, PostSource,
    PostTombstone, ProfileDetails, ProfileField, Reaction, RecoveryStatus, RelationshipStatus,
    SignedFriendAccept, SignedFriendRequest, UserInterest,
};
use chrono::Utc;
use ed25519_dalek::SigningKey;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

type RecoveryStatusRow = (Option<String>, Option<i64>, String, Option<String>, String);
pub type LocalSyncBundle = (Vec<Post>, Vec<Comment>, Vec<Reaction>, Vec<PostTombstone>);
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// 管理本機單一 SQLite 檔案（`hereon.db`）與分離式多媒體目錄（`media/`、`peer_cache/`）。
pub struct LocalStore {
    data_dir: PathBuf,
    db_path: PathBuf,
    media_dir: PathBuf,
    peer_cache_dir: PathBuf,
    conn: Mutex<Connection>,
}

impl LocalStore {
    /// 開啟或初始化本機資料目錄與 SQLite 資料庫，並啟用 WAL 與繁體中文 FTS5 Trigram 索引。
    pub fn open(data_dir: impl AsRef<Path>) -> Result<Self> {
        let data_dir = data_dir.as_ref().to_path_buf();
        let media_dir = data_dir.join("media");
        let peer_cache_dir = data_dir.join("peer_cache");
        std::fs::create_dir_all(&data_dir)?;
        std::fs::create_dir_all(&media_dir)?;
        std::fs::create_dir_all(&peer_cache_dir)?;

        let db_path = data_dir.join("hereon.db");
        let conn = Connection::open(&db_path)?;
        Self::init_schema(&conn)?;

        Ok(Self {
            data_dir,
            db_path,
            media_dir,
            peer_cache_dir,
            conn: Mutex::new(conn),
        })
    }

    /// 取得資料根目錄路徑。
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// 取得本機媒體儲存目錄路徑。
    pub fn media_dir(&self) -> &Path {
        &self.media_dir
    }

    /// 取得好友快取媒體目錄路徑。
    pub fn peer_cache_dir(&self) -> &Path {
        &self.peer_cache_dir
    }

    fn init_schema(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;

            -- 1. 本機使用者去中心化身分（僅一筆紀錄 id = 1）
            CREATE TABLE IF NOT EXISTS local_identity (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                pubkey TEXT NOT NULL,
                privkey_encrypted TEXT NOT NULL,
                display_name TEXT NOT NULL,
                bio TEXT NOT NULL DEFAULT '',
                profile_json TEXT NOT NULL DEFAULT '{}',
                recovery_key_encrypted TEXT,
                recovery_key_created_at INTEGER,
                security_question TEXT NOT NULL DEFAULT '',
                security_answer_encrypted TEXT,
                password_hint TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );

            -- 2. 應用程式設定（雙模式控制與網路選項）
            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            -- 3. 自訂分圈表
            CREATE TABLE IF NOT EXISTS circles (
                name TEXT PRIMARY KEY,
                color TEXT NOT NULL DEFAULT '#C85A32',
                sort_order INTEGER NOT NULL DEFAULT 0
            );

            -- 4. 好友關係與白名單表
            CREATE TABLE IF NOT EXISTS peers (
                peer_pubkey TEXT PRIMARY KEY,
                alias TEXT NOT NULL,
                is_allowed INTEGER NOT NULL DEFAULT 1,
                relationship TEXT NOT NULL DEFAULT 'accepted',
                request_message TEXT NOT NULL DEFAULT '',
                request_signature TEXT NOT NULL DEFAULT '',
                ticket_json TEXT,
                profile_json TEXT NOT NULL DEFAULT '{}',
                last_connected_at INTEGER,
                added_at INTEGER NOT NULL
            );

            -- 5. 好友與分圈多對多關聯表
            CREATE TABLE IF NOT EXISTS peer_circles (
                peer_pubkey TEXT NOT NULL,
                circle_name TEXT NOT NULL,
                PRIMARY KEY (peer_pubkey, circle_name),
                FOREIGN KEY (peer_pubkey) REFERENCES peers(peer_pubkey) ON DELETE CASCADE,
                FOREIGN KEY (circle_name) REFERENCES circles(name) ON DELETE CASCADE
            );

            -- 6. 貼文主表（is_local = 1 為本人貼文；is_local = 0 為可清除的閱讀快取）
            CREATE TABLE IF NOT EXISTS posts (
                post_id TEXT PRIMARY KEY,
                author_pubkey TEXT NOT NULL,
                author_name TEXT NOT NULL DEFAULT '',
                content_text TEXT NOT NULL,
                links_json TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                signature TEXT NOT NULL,
                is_local INTEGER NOT NULL DEFAULT 1,
                visibility TEXT NOT NULL DEFAULT 'friends',
                tags_json TEXT NOT NULL DEFAULT '[]'
            );

            -- 7. 多媒體分離儲存索引表
            CREATE TABLE IF NOT EXISTS media_assets (
                media_id TEXT PRIMARY KEY,
                post_id TEXT NOT NULL,
                media_type TEXT NOT NULL,
                mime_type TEXT NOT NULL,
                file_name TEXT NOT NULL,
                local_path TEXT NOT NULL,
                file_hash TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                is_local INTEGER NOT NULL DEFAULT 1,
                FOREIGN KEY (post_id) REFERENCES posts(post_id) ON DELETE CASCADE
            );

            -- 8. 留言回覆表
            CREATE TABLE IF NOT EXISTS comments (
                comment_id TEXT PRIMARY KEY,
                post_id TEXT NOT NULL,
                author_pubkey TEXT NOT NULL,
                author_name TEXT NOT NULL,
                content_text TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                signature TEXT NOT NULL,
                is_local INTEGER NOT NULL DEFAULT 1
            );

            -- 9. 表情回饋表
            CREATE TABLE IF NOT EXISTS reactions (
                reaction_id TEXT PRIMARY KEY,
                post_id TEXT NOT NULL,
                author_pubkey TEXT NOT NULL,
                emoji TEXT NOT NULL,
                active INTEGER NOT NULL DEFAULT 1,
                updated_at INTEGER NOT NULL,
                signature TEXT NOT NULL,
                is_local INTEGER NOT NULL DEFAULT 1
            );

            -- 10. 簽章刪文墓碑表（防止已刪除貼文被重複寫回）
            CREATE TABLE IF NOT EXISTS tombstones (
                post_id TEXT PRIMARY KEY,
                author_pubkey TEXT NOT NULL,
                deleted_at INTEGER NOT NULL,
                signature TEXT NOT NULL
            );

            -- 11. 透明的本機條件篩選規則表
            CREATE TABLE IF NOT EXISTS filter_rules (
                rule_id TEXT PRIMARY KEY,
                rule_type TEXT NOT NULL,
                pattern TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at INTEGER NOT NULL
            );

            -- 12. SQLite FTS5 中文 Trigram 全文檢索虛擬表
            CREATE VIRTUAL TABLE IF NOT EXISTS posts_fts USING fts5(
                post_id UNINDEXED,
                content_text,
                links_json,
                tokenize = 'trigram'
            );

            CREATE TRIGGER IF NOT EXISTS posts_ai AFTER INSERT ON posts BEGIN
                INSERT INTO posts_fts (post_id, content_text, links_json)
                VALUES (new.post_id, new.content_text, new.links_json);
            END;

            CREATE TRIGGER IF NOT EXISTS posts_ad AFTER DELETE ON posts BEGIN
                DELETE FROM posts_fts WHERE post_id = old.post_id;
            END;

            CREATE TRIGGER IF NOT EXISTS posts_au AFTER UPDATE ON posts BEGIN
                DELETE FROM posts_fts WHERE post_id = old.post_id;
                INSERT INTO posts_fts (post_id, content_text, links_json)
                VALUES (new.post_id, new.content_text, new.links_json);
            END;

            CREATE INDEX IF NOT EXISTS idx_posts_timeline ON posts(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_comments_post ON comments(post_id, created_at ASC);
            CREATE INDEX IF NOT EXISTS idx_reactions_post ON reactions(post_id);

            -- 13. 使用者興趣關鍵字表（手動設定 + 本機瀏覽習慣自動學習，絕不上傳）
            CREATE TABLE IF NOT EXISTS user_interests (
                keyword TEXT PRIMARY KEY,
                weight REAL NOT NULL DEFAULT 1.0,
                source TEXT NOT NULL DEFAULT 'manual',
                updated_at INTEGER NOT NULL
            );

            -- 14. 本機互動與瀏覽行為訊號表（純本機留存）
            CREATE TABLE IF NOT EXISTS interaction_events (
                event_id TEXT PRIMARY KEY,
                post_id TEXT NOT NULL,
                author_pubkey TEXT NOT NULL,
                event_type TEXT NOT NULL,
                media_type TEXT NOT NULL DEFAULT 'text',
                dwell_ms INTEGER NOT NULL DEFAULT 0,
                keywords_json TEXT NOT NULL DEFAULT '[]',
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_interactions_time ON interaction_events(created_at DESC);

            -- 15. 留言附帶媒體檔案表（獨立於貼文外鍵，支援留言附加相片／影片）
            CREATE TABLE IF NOT EXISTS comment_media_assets (
                media_id TEXT PRIMARY KEY,
                comment_id TEXT NOT NULL,
                post_id TEXT NOT NULL,
                media_type TEXT NOT NULL,
                mime_type TEXT NOT NULL,
                file_name TEXT NOT NULL,
                local_path TEXT NOT NULL,
                file_hash TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                is_local INTEGER NOT NULL DEFAULT 1
            );
            CREATE INDEX IF NOT EXISTS idx_comment_media_cid ON comment_media_assets(comment_id);

            -- 16. 簽章刪除留言墓碑表（防止已刪除留言重新寫回）
            CREATE TABLE IF NOT EXISTS comment_tombstones (
                comment_id TEXT PRIMARY KEY,
                post_id TEXT NOT NULL,
                author_pubkey TEXT NOT NULL,
                deleted_at INTEGER NOT NULL,
                signature TEXT NOT NULL
            );

            -- 17. 本人貼文觸及人數紀錄表（記錄曾讀取過該貼文的不同好友公鑰）
            CREATE TABLE IF NOT EXISTS post_reach (
                post_id TEXT NOT NULL,
                viewer_pubkey TEXT NOT NULL,
                first_seen_at INTEGER NOT NULL,
                last_seen_at INTEGER NOT NULL,
                PRIMARY KEY (post_id, viewer_pubkey)
            );

            -- 18. 一對一加密私訊對話紀錄表
            CREATE TABLE IF NOT EXISTS direct_messages (
                msg_id TEXT PRIMARY KEY,
                peer_pubkey TEXT NOT NULL,
                sender_pubkey TEXT NOT NULL,
                recipient_pubkey TEXT NOT NULL,
                content_text TEXT NOT NULL,
                links_json TEXT NOT NULL DEFAULT '[]',
                media_json TEXT NOT NULL DEFAULT '[]',
                created_at INTEGER NOT NULL,
                read_at INTEGER,
                signature TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_dm_peer_created ON direct_messages(peer_pubkey, created_at);

            -- 19. 私訊附件分離儲存索引表
            CREATE TABLE IF NOT EXISTS dm_media_assets (
                media_id TEXT PRIMARY KEY,
                msg_id TEXT NOT NULL,
                media_type TEXT NOT NULL,
                mime_type TEXT NOT NULL,
                file_name TEXT NOT NULL,
                local_path TEXT NOT NULL,
                file_hash TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                is_local INTEGER NOT NULL DEFAULT 1
            );
            CREATE INDEX IF NOT EXISTS idx_dm_media_msg ON dm_media_assets(msg_id);

            -- 20. 個人頭像與主頁封面媒體索引表
            CREATE TABLE IF NOT EXISTS profile_media_assets (
                media_id TEXT PRIMARY KEY,
                owner_pubkey TEXT NOT NULL,
                kind TEXT NOT NULL,
                mime_type TEXT NOT NULL,
                file_name TEXT NOT NULL,
                local_path TEXT NOT NULL,
                file_hash TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                is_local INTEGER NOT NULL DEFAULT 1
            );

            -- 21. 已刪除私訊墓碑表（防止重連同步時復活，並供發送端推播收回通知）
            CREATE TABLE IF NOT EXISTS dm_tombstones (
                msg_id TEXT PRIMARY KEY,
                peer_pubkey TEXT NOT NULL,
                sender_pubkey TEXT NOT NULL,
                recipient_pubkey TEXT NOT NULL,
                deleted_at INTEGER NOT NULL,
                signature TEXT NOT NULL DEFAULT '',
                local_only INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_dm_tombstones_peer ON dm_tombstones(peer_pubkey, deleted_at);
            ",
        )?;

        // 無痛升級既有資料庫的 posts 表欄位
        {
            let mut stmt = conn.prepare("PRAGMA table_info(posts)")?;
            let cols: Vec<String> = stmt
                .query_map([], |r| r.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if !cols.iter().any(|c| c == "visibility") {
                conn.execute(
                    "ALTER TABLE posts ADD COLUMN visibility TEXT NOT NULL DEFAULT 'friends'",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "tags_json") {
                conn.execute(
                    "ALTER TABLE posts ADD COLUMN tags_json TEXT NOT NULL DEFAULT '[]'",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "updated_at") {
                conn.execute(
                    "ALTER TABLE posts ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0",
                    [],
                )?;
            }
        }

        // 無痛升級既有資料庫的 comments 表欄位
        {
            let mut stmt = conn.prepare("PRAGMA table_info(comments)")?;
            let cols: Vec<String> = stmt
                .query_map([], |r| r.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if !cols.iter().any(|c| c == "links_json") {
                conn.execute(
                    "ALTER TABLE comments ADD COLUMN links_json TEXT NOT NULL DEFAULT '[]'",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "media_json") {
                conn.execute(
                    "ALTER TABLE comments ADD COLUMN media_json TEXT NOT NULL DEFAULT '[]'",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "updated_at") {
                conn.execute(
                    "ALTER TABLE comments ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0",
                    [],
                )?;
            }
        }

        // 清理舊版資料庫中同一人對同一則貼文的多筆表情，只保留最新一筆
        conn.execute(
            "DELETE FROM reactions
             WHERE EXISTS (
                 SELECT 1 FROM reactions r2
                 WHERE r2.post_id = reactions.post_id
                   AND r2.author_pubkey = reactions.author_pubkey
                   AND (r2.updated_at > reactions.updated_at
                        OR (r2.updated_at = reactions.updated_at AND r2.rowid > reactions.rowid))
             )",
            [],
        )?;

        // 無痛升級既有資料庫的 local_identity 與 peers 表欄位
        {
            let mut stmt = conn.prepare("PRAGMA table_info(local_identity)")?;
            let cols: Vec<String> = stmt
                .query_map([], |r| r.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if !cols.iter().any(|c| c == "profile_json") {
                conn.execute(
                    "ALTER TABLE local_identity ADD COLUMN profile_json TEXT NOT NULL DEFAULT '{}'",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "recovery_key_encrypted") {
                conn.execute(
                    "ALTER TABLE local_identity ADD COLUMN recovery_key_encrypted TEXT",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "recovery_key_created_at") {
                conn.execute(
                    "ALTER TABLE local_identity ADD COLUMN recovery_key_created_at INTEGER",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "security_question") {
                conn.execute(
                    "ALTER TABLE local_identity ADD COLUMN security_question TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "security_answer_encrypted") {
                conn.execute(
                    "ALTER TABLE local_identity ADD COLUMN security_answer_encrypted TEXT",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "password_hint") {
                conn.execute(
                    "ALTER TABLE local_identity ADD COLUMN password_hint TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
        }

        {
            let mut stmt = conn.prepare("PRAGMA table_info(peers)")?;
            let cols: Vec<String> = stmt
                .query_map([], |r| r.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if !cols.iter().any(|c| c == "relationship") {
                conn.execute(
                    "ALTER TABLE peers ADD COLUMN relationship TEXT NOT NULL DEFAULT 'accepted'",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "request_message") {
                conn.execute(
                    "ALTER TABLE peers ADD COLUMN request_message TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "request_signature") {
                conn.execute(
                    "ALTER TABLE peers ADD COLUMN request_signature TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "profile_json") {
                conn.execute(
                    "ALTER TABLE peers ADD COLUMN profile_json TEXT NOT NULL DEFAULT '{}'",
                    [],
                )?;
            }
        }

        // 預置常用分圈（若尚無分圈）
        let circle_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM circles", [], |r| r.get(0))?;
        if circle_count == 0 {
            conn.execute_batch(
                "
                INSERT OR IGNORE INTO circles (name, color, sort_order) VALUES
                    ('預設', '#64748B', 0),
                    ('家人', '#C85A32', 1),
                    ('摯友', '#1E8E68', 2),
                    ('同好', '#2563EB', 3);
                ",
            )?;
        }

        // 預置預設隱私與網路設定
        conn.execute_batch(
            "
            INSERT OR IGNORE INTO app_settings (key, value) VALUES
                ('strict_ephemeral_mode', 'true'),
                ('cache_peer_posts', 'false'),
                ('direct_only_p2p', 'false');
            ",
        )?;

        Ok(())
    }

    fn lock_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| HereonError::Db(rusqlite::Error::InvalidQuery))
    }

    /// 檢查本機是否已建立去中心化身分。
    pub fn has_identity(&self) -> Result<bool> {
        let conn = self.lock_conn()?;
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM local_identity WHERE id = 1", [], |r| {
                r.get(0)
            })?;
        Ok(count > 0)
    }

    /// 初始化全新本機 Ed25519 身分金鑰，並以 Argon2id + XChaCha20-Poly1305 加密儲存。
    pub fn init_identity(&self, display_name: &str, password: &str) -> Result<(IdentityInfo, SigningKey)> {
        let (info, signing_key, _) =
            self.init_identity_with_recovery(display_name, password, None, None, None)?;
        Ok((info, signing_key))
    }

    /// 初始化全新本機 Ed25519 身分金鑰，同時自動產生緊急救援碼，並可選填密碼提示與安全問題。
    pub fn init_identity_with_recovery(
        &self,
        display_name: &str,
        password: &str,
        password_hint: Option<&str>,
        security_question: Option<&str>,
        security_answer: Option<&str>,
    ) -> Result<(IdentityInfo, SigningKey, String)> {
        let clean_name = display_name.trim();
        if clean_name.is_empty() {
            return Err(HereonError::InvalidInput("顯示名稱不可為空".to_string()));
        }
        if password.chars().count() < 4 {
            return Err(HereonError::InvalidInput(
                "登入密碼長度至少需 4 個字元".to_string(),
            ));
        }
        if self.has_identity()? {
            return Err(HereonError::InvalidInput(
                "本機身分已存在，請直接輸入密碼解鎖".to_string(),
            ));
        }

        let hint_clean = password_hint.unwrap_or("").trim().to_string();
        if hint_clean.chars().count() > 120 {
            return Err(HereonError::InvalidInput(
                "密碼提示長度不可超過 120 個字元".to_string(),
            ));
        }
        if !hint_clean.is_empty() && hint_clean == password {
            return Err(HereonError::InvalidInput(
                "密碼提示不可與登入密碼完全相同，以免降低安全性".to_string(),
            ));
        }

        let q_clean = security_question.unwrap_or("").trim().to_string();
        let a_raw = security_answer.unwrap_or("").trim();
        if (!q_clean.is_empty() && a_raw.is_empty()) || (q_clean.is_empty() && !a_raw.is_empty()) {
            return Err(HereonError::InvalidInput(
                "若要設定安全提示問題，請同時填寫問題與答案".to_string(),
            ));
        }
        if q_clean.chars().count() > 160 {
            return Err(HereonError::InvalidInput(
                "安全提示問題不可超過 160 個字元".to_string(),
            ));
        }

        let secret_bytes = generate_secret_bytes()?;
        let signing_key = signing_key_from_bytes(&secret_bytes);
        let pubkey = pubkey_hex(&signing_key);
        let encrypted_blob = encrypt_secret_key(&secret_bytes, password)?;
        let encrypted_json = serde_json::to_string(&encrypted_blob)?;

        let recovery_key = generate_recovery_key()?;
        let recovery_blob = encrypt_secret_with_recovery_key(&secret_bytes, &recovery_key)?;
        let recovery_json = serde_json::to_string(&recovery_blob)?;

        let sec_answer_json: Option<String> = if !q_clean.is_empty() {
            let sec_blob = encrypt_secret_with_security_answer(&secret_bytes, a_raw)?;
            Some(serde_json::to_string(&sec_blob)?)
        } else {
            None
        };

        let now = Utc::now().timestamp();
        let default_profile = ProfileDetails::default();
        let profile_json = serde_json::to_string(&default_profile)?;

        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO local_identity (
                id, pubkey, privkey_encrypted, display_name, bio, profile_json,
                recovery_key_encrypted, recovery_key_created_at,
                security_question, security_answer_encrypted, password_hint,
                created_at, updated_at
             ) VALUES (1, ?1, ?2, ?3, '', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                pubkey,
                encrypted_json,
                clean_name,
                profile_json,
                recovery_json,
                now,
                q_clean,
                sec_answer_json,
                hint_clean,
                now,
                now
            ],
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO app_settings (key, value) VALUES ('display_name', ?1)",
            params![clean_name],
        )?;

        let info = IdentityInfo {
            pubkey,
            display_name: clean_name.to_string(),
            bio: String::new(),
            profile: default_profile,
            created_at: now,
            updated_at: now,
        };
        Ok((info, signing_key, recovery_key))
    }

    fn parse_profile_json(raw: Option<&str>, fallback_bio: Option<&str>) -> ProfileDetails {
        let mut profile: ProfileDetails = raw
            .and_then(|s| serde_json::from_str::<ProfileDetails>(s).ok())
            .unwrap_or_default();
        if profile.bio.value.trim().is_empty()
            && let Some(fb) = fallback_bio
                && !fb.trim().is_empty() {
                    profile.bio = ProfileField {
                        value: fb.trim().to_string(),
                        visible: true,
                    };
                }
        profile
    }

    /// 使用本機保護密碼解密並載入 `SigningKey`。
    pub fn unlock_identity(&self, password: &str) -> Result<(IdentityInfo, SigningKey)> {
        let conn = self.lock_conn()?;
        let row: Option<(String, String, String, String, String, i64, i64)> = conn
            .query_row(
                "SELECT pubkey, privkey_encrypted, display_name, bio, profile_json, created_at, updated_at
                 FROM local_identity WHERE id = 1",
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()?;

        let Some((pubkey, priv_json, display_name, bio, profile_json, created_at, updated_at)) = row else {
            return Err(HereonError::NotFound("尚未建立本機去中心化身分".to_string()));
        };

        let blob: EncryptedKeyBlob = serde_json::from_str(&priv_json)?;
        let secret = decrypt_secret_key(&blob, password)?;
        let signing_key = signing_key_from_bytes(&secret);
        let profile = Self::parse_profile_json(Some(&profile_json), Some(&bio));

        Ok((
            IdentityInfo {
                pubkey,
                display_name,
                bio,
                profile,
                created_at,
                updated_at,
            },
            signing_key,
        ))
    }

    /// 讀取公開的本機身分資訊（不含私鑰）。
    pub fn get_identity_info(&self) -> Result<Option<IdentityInfo>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT pubkey, display_name, bio, profile_json, created_at, updated_at FROM local_identity WHERE id = 1",
            [],
            |r| {
                let bio: String = r.get(2)?;
                let profile_json: String = r.get(3)?;
                let profile = Self::parse_profile_json(Some(&profile_json), Some(&bio));
                Ok(IdentityInfo {
                    pubkey: r.get(0)?,
                    display_name: r.get(1)?,
                    bio,
                    profile,
                    created_at: r.get(4)?,
                    updated_at: r.get(5)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    /// 更新個人顯示名稱與簡介（維持向下相容）。
    pub fn update_profile(&self, display_name: &str, bio: &str) -> Result<IdentityInfo> {
        let mut current = self
            .get_identity_info()?
            .ok_or_else(|| HereonError::NotFound("本機身分不存在".to_string()))?
            .profile;
        current.bio = ProfileField {
            value: bio.trim().to_string(),
            visible: current.bio.visible,
        };
        self.update_profile_details(display_name, &current)
    }

    /// 更新完整的「關於我」個人資料與各欄位公開／隱藏設定。
    pub fn update_profile_details(
        &self,
        display_name: &str,
        profile: &ProfileDetails,
    ) -> Result<IdentityInfo> {
        let clean_name = display_name.trim();
        if clean_name.is_empty() {
            return Err(HereonError::InvalidInput("顯示名稱不可為空".to_string()));
        }
        let now = Utc::now().timestamp();
        // 舊欄位 bio 僅在 bio 設為對好友公開時才保留文字，避免無意間對外部洩漏
        let public_bio = if profile.bio.visible {
            profile.bio.value.trim().to_string()
        } else {
            String::new()
        };
        let profile_json = serde_json::to_string(profile)?;
        {
            let conn = self.lock_conn()?;
            conn.execute(
                "UPDATE local_identity SET display_name = ?1, bio = ?2, profile_json = ?3, updated_at = ?4 WHERE id = 1",
                params![clean_name, public_bio, profile_json, now],
            )?;
            conn.execute(
                "INSERT OR REPLACE INTO app_settings (key, value) VALUES ('display_name', ?1)",
                params![clean_name],
            )?;
        }
        self.get_identity_info()?
            .ok_or_else(|| HereonError::NotFound("本機身分不存在".to_string()))
    }

    /// 驗證輸入密碼是否可解密本機私鑰（供設定頁啟用記憶密碼／生物辨識時確認身分）。
    pub fn verify_identity_password(&self, password: &str) -> Result<bool> {
        Ok(self.unlock_identity(password).is_ok())
    }

    /// 驗證舊密碼並以新密碼重新加密同一把本機 Ed25519 私鑰（不影響既有公鑰、貼文簽章與好友關係）。
    pub fn change_identity_password(&self, old_password: &str, new_password: &str) -> Result<()> {
        if new_password.chars().count() < 4 {
            return Err(HereonError::InvalidInput(
                "新密碼長度至少需 4 個字元".to_string(),
            ));
        }
        let (_, signing_key) = self.unlock_identity(old_password)?;
        let secret_bytes = signing_key.to_bytes();
        let new_blob = encrypt_secret_key(&secret_bytes, new_password)?;
        let new_json = serde_json::to_string(&new_blob)?;
        let now = Utc::now().timestamp();

        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE local_identity SET privkey_encrypted = ?1, updated_at = ?2 WHERE id = 1",
            params![new_json, now],
        )?;
        Ok(())
    }

    /// 讀取本機身分之忘記密碼救援設定狀態（未解鎖亦可讀取，不含任何密文與答案）。
    pub fn get_recovery_status(&self) -> Result<RecoveryStatus> {
        let conn = self.lock_conn()?;
        let row: Option<RecoveryStatusRow> = conn
            .query_row(
                "SELECT recovery_key_encrypted, recovery_key_created_at, security_question, security_answer_encrypted, password_hint
                 FROM local_identity WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((rec_enc, rec_ts, sec_q, sec_ans_enc, hint)) = row else {
            return Ok(RecoveryStatus::default());
        };
        Ok(RecoveryStatus {
            has_recovery_key: rec_enc.as_deref().is_some_and(|s| !s.is_empty()),
            recovery_key_created_at: rec_ts,
            has_security_question: !sec_q.trim().is_empty()
                && sec_ans_enc.as_deref().is_some_and(|s| !s.is_empty()),
            security_question: sec_q,
            password_hint: hint,
        })
    }

    /// 驗證目前密碼並產生／輪替全新緊急救援碼（舊救援碼將立即失效）。
    pub fn regenerate_recovery_key(
        &self,
        current_password: &str,
    ) -> Result<(String, RecoveryStatus)> {
        let (_, signing_key) = self.unlock_identity(current_password)?;
        let secret_bytes = signing_key.to_bytes();
        let recovery_key = generate_recovery_key()?;
        let recovery_blob = encrypt_secret_with_recovery_key(&secret_bytes, &recovery_key)?;
        let recovery_json = serde_json::to_string(&recovery_blob)?;
        let now = Utc::now().timestamp();

        {
            let conn = self.lock_conn()?;
            conn.execute(
                "UPDATE local_identity SET recovery_key_encrypted = ?1, recovery_key_created_at = ?2, updated_at = ?3 WHERE id = 1",
                params![recovery_json, now, now],
            )?;
        }

        let status = self.get_recovery_status()?;
        Ok((recovery_key, status))
    }

    /// 驗證目前密碼並更新密碼提示與安全提示問題（可用於既有用戶補設或修改救援選項）。
    pub fn update_recovery_options(
        &self,
        current_password: &str,
        password_hint: Option<&str>,
        security_question: Option<&str>,
        security_answer: Option<&str>,
        clear_security_question: bool,
    ) -> Result<RecoveryStatus> {
        let (_, signing_key) = self.unlock_identity(current_password)?;
        let secret_bytes = signing_key.to_bytes();
        let now = Utc::now().timestamp();

        if let Some(hint) = password_hint {
            let hint_clean = hint.trim();
            if hint_clean.chars().count() > 120 {
                return Err(HereonError::InvalidInput(
                    "密碼提示長度不可超過 120 個字元".to_string(),
                ));
            }
            if !hint_clean.is_empty() && hint_clean == current_password {
                return Err(HereonError::InvalidInput(
                    "密碼提示不可與登入密碼完全相同，以免降低安全性".to_string(),
                ));
            }
            let conn = self.lock_conn()?;
            conn.execute(
                "UPDATE local_identity SET password_hint = ?1, updated_at = ?2 WHERE id = 1",
                params![hint_clean, now],
            )?;
        }

        if clear_security_question {
            let conn = self.lock_conn()?;
            conn.execute(
                "UPDATE local_identity SET security_question = '', security_answer_encrypted = NULL, updated_at = ?1 WHERE id = 1",
                params![now],
            )?;
        } else if security_question.is_some() || security_answer.is_some() {
            let q_clean = security_question.unwrap_or("").trim();
            let a_raw = security_answer.unwrap_or("").trim();
            if q_clean.is_empty() || a_raw.is_empty() {
                return Err(HereonError::InvalidInput(
                    "設定安全提示問題時，問題與答案皆不可為空".to_string(),
                ));
            }
            if q_clean.chars().count() > 160 {
                return Err(HereonError::InvalidInput(
                    "安全提示問題不可超過 160 個字元".to_string(),
                ));
            }
            let sec_blob = encrypt_secret_with_security_answer(&secret_bytes, a_raw)?;
            let sec_json = serde_json::to_string(&sec_blob)?;
            let conn = self.lock_conn()?;
            conn.execute(
                "UPDATE local_identity SET security_question = ?1, security_answer_encrypted = ?2, updated_at = ?3 WHERE id = 1",
                params![q_clean, sec_json, now],
            )?;
        }

        self.get_recovery_status()
    }

    /// 透過緊急救援碼（`HRN1-...`）重設登入密碼，完整保留既有公鑰、貼文、好友與私訊資料。
    pub fn reset_password_with_recovery_key(
        &self,
        recovery_key: &str,
        new_password: &str,
    ) -> Result<(IdentityInfo, SigningKey)> {
        if new_password.chars().count() < 4 {
            return Err(HereonError::InvalidInput(
                "新密碼長度至少需 4 個字元".to_string(),
            ));
        }
        let (pubkey, rec_json_opt) = {
            let conn = self.lock_conn()?;
            let row: Option<(String, Option<String>)> = conn
                .query_row(
                    "SELECT pubkey, recovery_key_encrypted FROM local_identity WHERE id = 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some(pair) = row else {
                return Err(HereonError::NotFound("尚未建立本機去中心化身分".to_string()));
            };
            pair
        };
        let Some(rec_json) = rec_json_opt.filter(|s| !s.is_empty()) else {
            return Err(HereonError::InvalidInput(
                "此帳號尚未建立緊急救援碼".to_string(),
            ));
        };
        let blob: EncryptedKeyBlob = serde_json::from_str(&rec_json)?;
        let secret = decrypt_secret_with_recovery_key(&blob, recovery_key)?;
        self.apply_recovered_secret(&pubkey, &secret, new_password)
    }

    /// 透過安全提示問題答案重設登入密碼，完整保留既有公鑰、貼文、好友與私訊資料。
    pub fn reset_password_with_security_answer(
        &self,
        answer: &str,
        new_password: &str,
    ) -> Result<(IdentityInfo, SigningKey)> {
        if new_password.chars().count() < 4 {
            return Err(HereonError::InvalidInput(
                "新密碼長度至少需 4 個字元".to_string(),
            ));
        }
        let (pubkey, sec_q, sec_json_opt) = {
            let conn = self.lock_conn()?;
            let row: Option<(String, String, Option<String>)> = conn
                .query_row(
                    "SELECT pubkey, security_question, security_answer_encrypted FROM local_identity WHERE id = 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let Some(tuple) = row else {
                return Err(HereonError::NotFound("尚未建立本機去中心化身分".to_string()));
            };
            tuple
        };
        let Some(sec_json) = sec_json_opt.filter(|s| !s.is_empty() && !sec_q.trim().is_empty()) else {
            return Err(HereonError::InvalidInput(
                "此帳號尚未設定安全提示問題".to_string(),
            ));
        };
        let blob: EncryptedKeyBlob = serde_json::from_str(&sec_json)?;
        let secret = decrypt_secret_with_security_answer(&blob, answer)?;
        self.apply_recovered_secret(&pubkey, &secret, new_password)
    }

    fn apply_recovered_secret(
        &self,
        expected_pubkey: &str,
        secret: &[u8; 32],
        new_password: &str,
    ) -> Result<(IdentityInfo, SigningKey)> {
        let signing_key = signing_key_from_bytes(secret);
        if pubkey_hex(&signing_key) != expected_pubkey {
            return Err(HereonError::Crypto(
                "解密後的私鑰與既有身分公鑰不相符".to_string(),
            ));
        }
        let new_blob = encrypt_secret_key(secret, new_password)?;
        let new_json = serde_json::to_string(&new_blob)?;
        let now = Utc::now().timestamp();

        {
            let conn = self.lock_conn()?;
            conn.execute(
                "UPDATE local_identity SET privkey_encrypted = ?1, updated_at = ?2 WHERE id = 1",
                params![new_json, now],
            )?;
        }

        let info = self
            .get_identity_info()?
            .ok_or_else(|| HereonError::NotFound("本機身分不存在".to_string()))?;
        Ok((info, signing_key))
    }

    /// 主動釋放本機 SQLite 檔案控制代碼（切換為暫存記憶體連線，供 Windows 安全重置或還原使用）。
    pub fn release_db_handle(&self) -> Result<()> {
        let mut conn = self.lock_conn()?;
        let mem = Connection::open_in_memory()?;
        *conn = mem;
        Ok(())
    }

    /// 清除本機資料庫與所有媒體檔案，供忘記密碼且無任何救援方式時重置並重新建立身分。
    pub fn reset_local_storage(data_dir: &Path) -> Result<()> {
        for suffix in ["hereon.db", "hereon.db-wal", "hereon.db-shm"] {
            let p = data_dir.join(suffix);
            if p.exists() {
                std::fs::remove_file(p)?;
            }
        }
        for sub in ["media", "peer_cache"] {
            let dir = data_dir.join(sub);
            if dir.exists() {
                std::fs::remove_dir_all(&dir)?;
            }
            std::fs::create_dir_all(&dir)?;
        }
        Ok(())
    }

    /// 儲存本機大頭貼或主頁封面圖片至 `data/media/`，並記錄於 `profile_media_assets`。
    pub fn save_local_profile_media(
        &self,
        own_pubkey: &str,
        kind: &str,
        file_name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<MediaAsset> {
        if !mime_type.starts_with("image/") {
            return Err(HereonError::InvalidInput(
                "頭像與封面僅支援圖片格式（JPG / PNG / WebP）".to_string(),
            ));
        }
        let asset = self.store_media_blob("profile", file_name, mime_type, bytes)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO profile_media_assets
                (media_id, owner_pubkey, kind, mime_type, file_name, local_path, file_hash, size_bytes, is_local)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1)",
            params![
                asset.media_id,
                own_pubkey.trim().to_ascii_lowercase(),
                kind,
                asset.mime_type,
                asset.file_name,
                asset.local_path,
                asset.file_hash,
                asset.size_bytes as i64,
            ],
        )?;
        Ok(asset)
    }

    /// 儲存好友同步過來的頭像或封面圖片至 `data/peer_cache/`。
    pub fn save_cached_profile_media(
        &self,
        owner_pubkey: &str,
        kind: &str,
        media_id: &str,
        mime_type: &str,
        file_hash: &str,
        bytes: &[u8],
    ) -> Result<()> {
        let ext = match mime_type {
            "image/png" => "png",
            "image/webp" => "webp",
            "image/gif" => "gif",
            _ => "jpg",
        };
        let file_name = format!("{media_id}.{ext}");
        let disk_path = self.peer_cache_dir.join(&file_name);
        std::fs::write(&disk_path, bytes)?;
        let rel_path = format!("peer_cache/{file_name}");

        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO profile_media_assets
                (media_id, owner_pubkey, kind, mime_type, file_name, local_path, file_hash, size_bytes, is_local)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
            params![
                media_id,
                owner_pubkey.trim().to_ascii_lowercase(),
                kind,
                mime_type,
                file_name,
                rel_path,
                file_hash,
                bytes.len() as i64,
            ],
        )?;
        Ok(())
    }

    /// 更新本機使用者的大頭貼或封面媒體 ID，並回傳最新 `IdentityInfo`。
    pub fn set_identity_profile_media(
        &self,
        kind: &str,
        media_id: Option<String>,
    ) -> Result<IdentityInfo> {
        let current = self
            .get_identity_info()?
            .ok_or_else(|| HereonError::NotFound("本機身分不存在".to_string()))?;
        let mut profile = current.profile;
        match kind {
            "avatar" => profile.avatar_media_id = media_id,
            "cover" => profile.cover_media_id = media_id,
            _ => {
                return Err(HereonError::InvalidInput("不支援的個人圖片類型".to_string()));
            }
        }
        self.update_profile_details(&current.display_name, &profile)
    }

    /// 查詢特定頭像或封面媒體 ID 所屬的好友公鑰（用於向遠端好友節點按需抓取頭像）。
    pub fn find_profile_media_owner(&self, media_id: &str) -> Result<Option<String>> {
        let conn = self.lock_conn()?;
        if let Some(owner) = conn
            .query_row(
                "SELECT owner_pubkey FROM profile_media_assets WHERE media_id = ?1",
                params![media_id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            return Ok(Some(owner));
        }
        drop(conn);
        // 若尚無資產紀錄，比對 peers 表內已同步的 profile_json
        for peer in self.list_peers()? {
            if let Some(ref prof) = peer.profile
                && (prof.avatar_media_id.as_deref() == Some(media_id)
                    || prof.cover_media_id.as_deref() == Some(media_id))
                {
                    return Ok(Some(peer.peer_pubkey));
                }
        }
        Ok(None)
    }

    /// 讀取應用程式隱私與 P2P 設定。
    pub fn get_settings(&self) -> Result<AppSettings> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT key, value FROM app_settings")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;

        let mut settings = AppSettings::default();
        for row in rows {
            let (k, v) = row?;
            match k.as_str() {
                "strict_ephemeral_mode" => settings.strict_ephemeral_mode = v == "true",
                "cache_peer_posts" => settings.cache_peer_posts = v == "true",
                "direct_only_p2p" => settings.direct_only_p2p = v == "true",
                "display_name" => settings.display_name = v,
                "learning_enabled" => settings.learning_enabled = v != "false",
                "preferred_media" => settings.preferred_media = v,
                "rec_freshness_weight" => {
                    if let Ok(val) = v.parse::<f64>() {
                        settings.rec_freshness_weight = val;
                    }
                }
                "rec_interest_weight" => {
                    if let Ok(val) = v.parse::<f64>() {
                        settings.rec_interest_weight = val;
                    }
                }
                "rec_media_weight" => {
                    if let Ok(val) = v.parse::<f64>() {
                        settings.rec_media_weight = val;
                    }
                }
                "rec_affinity_weight" => {
                    if let Ok(val) = v.parse::<f64>() {
                        settings.rec_affinity_weight = val;
                    }
                }
                "allow_friend_recommendations" => {
                    settings.allow_friend_recommendations = v != "false";
                }
                "ai_control_enabled" => settings.ai_control_enabled = v != "false",
                "ai_api_token" => settings.ai_api_token = v,
                _ => {}
            }
        }
        if settings.ai_api_token.trim().is_empty() {
            let generated = Uuid::new_v4().simple().to_string();
            conn.execute(
                "INSERT OR REPLACE INTO app_settings (key, value) VALUES ('ai_api_token', ?1)",
                params![generated],
            )?;
            settings.ai_api_token = generated;
        }
        if let Ok(Some(name)) = conn
            .query_row(
                "SELECT display_name FROM local_identity WHERE id = 1",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()
        {
            settings.display_name = name;
        }
        Ok(settings)
    }

    /// 更新應用程式隱私、P2P 與推薦引擎設定。
    pub fn update_settings(&self, new_settings: &AppSettings) -> Result<AppSettings> {
        {
            let conn = self.lock_conn()?;
            let mut pairs = vec![
                (
                    "strict_ephemeral_mode",
                    if new_settings.strict_ephemeral_mode { "true" } else { "false" }.to_string(),
                ),
                (
                    "cache_peer_posts",
                    if new_settings.cache_peer_posts { "true" } else { "false" }.to_string(),
                ),
                (
                    "direct_only_p2p",
                    if new_settings.direct_only_p2p { "true" } else { "false" }.to_string(),
                ),
                (
                    "learning_enabled",
                    if new_settings.learning_enabled { "true" } else { "false" }.to_string(),
                ),
                ("preferred_media", new_settings.preferred_media.clone()),
                ("rec_freshness_weight", new_settings.rec_freshness_weight.to_string()),
                ("rec_interest_weight", new_settings.rec_interest_weight.to_string()),
                ("rec_media_weight", new_settings.rec_media_weight.to_string()),
                ("rec_affinity_weight", new_settings.rec_affinity_weight.to_string()),
                (
                    "allow_friend_recommendations",
                    if new_settings.allow_friend_recommendations { "true" } else { "false" }.to_string(),
                ),
                (
                    "ai_control_enabled",
                    if new_settings.ai_control_enabled { "true" } else { "false" }.to_string(),
                ),
            ];
            if !new_settings.ai_api_token.trim().is_empty() {
                pairs.push(("ai_api_token", new_settings.ai_api_token.trim().to_string()));
            }
            for (k, v) in pairs {
                conn.execute(
                    "INSERT OR REPLACE INTO app_settings (key, value) VALUES (?1, ?2)",
                    params![k, v],
                )?;
            }
        }
        self.get_settings()
    }

    /// 重新產生外部 AI 助手使用的安全存取金鑰。
    pub fn rotate_ai_api_token(&self) -> Result<String> {
        let next = Uuid::new_v4().simple().to_string();
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO app_settings (key, value) VALUES ('ai_api_token', ?1)",
            params![next],
        )?;
        Ok(next)
    }

    /// 行動端首次啟動預設：開啟本機保存動態以減少手機休眠斷線時看不到朋友貼文的問題（不覆寫使用者後續修改）。
    pub fn ensure_mobile_defaults(&self) -> Result<()> {
        let conn = self.lock_conn()?;
        let applied: Option<String> = conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = 'mobile_defaults_applied'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if applied.is_some() {
            return Ok(());
        }
        conn.execute_batch(
            "
            INSERT OR REPLACE INTO app_settings (key, value) VALUES
                ('strict_ephemeral_mode', 'false'),
                ('cache_peer_posts', 'true'),
                ('mobile_defaults_applied', 'true');
            ",
        )?;
        Ok(())
    }

    /// 列出所有自訂分圈。
    pub fn list_circles(&self) -> Result<Vec<Circle>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT name, color, sort_order FROM circles ORDER BY sort_order ASC, name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Circle {
                name: r.get(0)?,
                color: r.get(1)?,
                sort_order: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 新增自訂分圈。
    pub fn create_circle(&self, name: &str, color: Option<&str>) -> Result<Circle> {
        let clean = name.trim();
        if clean.is_empty() || clean == "全部" || clean == "__self__" {
            return Err(HereonError::InvalidInput("分圈名稱無效或為系統保留字".to_string()));
        }
        let color = color.unwrap_or("#C85A32").trim();
        let conn = self.lock_conn()?;
        let max_order: i64 =
            conn.query_row("SELECT COALESCE(MAX(sort_order), 0) FROM circles", [], |r| {
                r.get(0)
            })?;
        conn.execute(
            "INSERT OR IGNORE INTO circles (name, color, sort_order) VALUES (?1, ?2, ?3)",
            params![clean, color, max_order + 1],
        )?;
        Ok(Circle {
            name: clean.to_string(),
            color: color.to_string(),
            sort_order: max_order + 1,
        })
    }

    /// 刪除自訂分圈（不可刪除「預設」）。
    pub fn delete_circle(&self, name: &str) -> Result<()> {
        if name == "預設" {
            return Err(HereonError::InvalidInput("「預設」分圈不可刪除".to_string()));
        }
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM circles WHERE name = ?1", params![name])?;
        Ok(())
    }

    /// 新增或更新好友白名單及其多對多分圈。
    pub fn upsert_peer(
        &self,
        peer_pubkey: &str,
        alias: &str,
        circles: &[String],
        is_allowed: bool,
        ticket_json: Option<&str>,
    ) -> Result<Peer> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        if clean_pk.len() != 64 || !clean_pk.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(HereonError::InvalidInput(
                "好友公鑰格式錯誤，必須為 64 字元十六進位".to_string(),
            ));
        }
        let clean_alias = if alias.trim().is_empty() {
            format!("好友 {}", &clean_pk[..8])
        } else {
            alias.trim().to_string()
        };
        let now = Utc::now().timestamp();

        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            let rel = if is_allowed {
                RelationshipStatus::Accepted.as_str()
            } else {
                RelationshipStatus::Blocked.as_str()
            };
            tx.execute(
                "INSERT INTO peers (peer_pubkey, alias, is_allowed, relationship, request_message, request_signature, ticket_json, last_connected_at, added_at)
                 VALUES (?1, ?2, ?3, ?4, '', '', ?5, NULL, ?6)
                 ON CONFLICT(peer_pubkey) DO UPDATE SET
                    alias = excluded.alias,
                    is_allowed = excluded.is_allowed,
                    relationship = excluded.relationship,
                    ticket_json = COALESCE(excluded.ticket_json, peers.ticket_json)",
                params![
                    clean_pk,
                    clean_alias,
                    if is_allowed { 1 } else { 0 },
                    rel,
                    ticket_json,
                    now
                ],
            )?;
            Self::replace_peer_circles_tx(&tx, &clean_pk, circles)?;
            tx.commit()?;
        }

        self.get_peer(&clean_pk)?
            .ok_or_else(|| HereonError::NotFound("寫入好友後無法讀取".to_string()))
    }

    /// 類 FB 主動送出好友邀請：寫入 `outgoing_pending`；若對方先前已寄邀請給本機則自動升級為 `accepted`（回傳 `auto_accepted = true`）。
    pub fn upsert_outgoing_friend_request(
        &self,
        peer_pubkey: &str,
        alias: &str,
        circles: &[String],
        message: &str,
        ticket_json: Option<&str>,
    ) -> Result<(Peer, bool)> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        if clean_pk.len() != 64 || !clean_pk.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(HereonError::InvalidInput(
                "好友公鑰格式錯誤，必須為 64 字元十六進位".to_string(),
            ));
        }
        let clean_alias = if alias.trim().is_empty() {
            format!("好友 {}", &clean_pk[..8])
        } else {
            alias.trim().to_string()
        };
        let now = Utc::now().timestamp();
        let mut auto_accepted = false;

        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            let existing: Option<(String, i64)> = tx
                .query_row(
                    "SELECT relationship, is_allowed FROM peers WHERE peer_pubkey = ?1",
                    params![clean_pk],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;

            if let Some((rel, allowed)) = existing {
                let status = RelationshipStatus::from_str_lossy(&rel);
                if status == RelationshipStatus::Blocked || allowed == 0 {
                    // 若之前封鎖過，主動加回好友會解除封鎖並送出邀請
                    tx.execute(
                        "UPDATE peers
                         SET alias = ?1, is_allowed = 0, relationship = 'outgoing_pending',
                             request_message = ?2, ticket_json = COALESCE(?3, ticket_json)
                         WHERE peer_pubkey = ?4",
                        params![clean_alias, message.trim(), ticket_json, clean_pk],
                    )?;
                } else if status == RelationshipStatus::IncomingPending || status == RelationshipStatus::Accepted {
                    auto_accepted = status == RelationshipStatus::IncomingPending;
                    tx.execute(
                        "UPDATE peers
                         SET alias = ?1, is_allowed = 1, relationship = 'accepted',
                             ticket_json = COALESCE(?2, ticket_json)
                         WHERE peer_pubkey = ?3",
                        params![clean_alias, ticket_json, clean_pk],
                    )?;
                } else {
                    tx.execute(
                        "UPDATE peers
                         SET alias = ?1, request_message = ?2,
                             ticket_json = COALESCE(?3, ticket_json)
                         WHERE peer_pubkey = ?4",
                        params![clean_alias, message.trim(), ticket_json, clean_pk],
                    )?;
                }
            } else {
                tx.execute(
                    "INSERT INTO peers (peer_pubkey, alias, is_allowed, relationship, request_message, request_signature, ticket_json, last_connected_at, added_at)
                     VALUES (?1, ?2, 0, 'outgoing_pending', ?3, '', ?4, NULL, ?5)",
                    params![clean_pk, clean_alias, message.trim(), ticket_json, now],
                )?;
            }

            Self::replace_peer_circles_tx(&tx, &clean_pk, circles)?;
            tx.commit()?;
        }

        let peer = self
            .get_peer(&clean_pk)?
            .ok_or_else(|| HereonError::NotFound("寫入好友邀請後無法讀取".to_string()))?;
        Ok((peer, auto_accepted))
    }

    /// 接收遠端傳來的好友邀請（驗簽通過後寫入 `incoming_pending`；若我方先前已發送過邀請則自動升為 `accepted`）。
    pub fn upsert_incoming_friend_request(
        &self,
        req: &SignedFriendRequest,
    ) -> Result<(Peer, bool)> {
        if !verify_friend_request(req) {
            return Err(HereonError::Crypto("好友邀請 Ed25519 數位簽章驗證失敗".to_string()));
        }
        let clean_pk = req.from_pubkey.trim().to_ascii_lowercase();
        let clean_name = if req.from_name.trim().is_empty() {
            format!("好友 {}", &clean_pk[..8])
        } else {
            req.from_name.trim().to_string()
        };
        let ticket_json = serde_json::to_string(&req.from_ticket)?;
        let now = Utc::now().timestamp();
        let mut auto_accepted = false;

        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            let existing: Option<(String, i64)> = tx
                .query_row(
                    "SELECT relationship, is_allowed FROM peers WHERE peer_pubkey = ?1",
                    params![clean_pk],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;

            if let Some((rel, _allowed)) = existing {
                let status = RelationshipStatus::from_str_lossy(&rel);
                if status == RelationshipStatus::Blocked {
                    return Err(HereonError::Auth("該節點已被封鎖，拒收好友邀請".to_string()));
                }
                if status == RelationshipStatus::OutgoingPending || status == RelationshipStatus::Accepted {
                    auto_accepted = status == RelationshipStatus::OutgoingPending;
                    tx.execute(
                        "UPDATE peers
                         SET is_allowed = 1, relationship = 'accepted',
                             ticket_json = ?1
                         WHERE peer_pubkey = ?2",
                        params![ticket_json, clean_pk],
                    )?;
                } else {
                    tx.execute(
                        "UPDATE peers
                         SET alias = ?1, request_message = ?2, request_signature = ?3,
                             ticket_json = ?4
                         WHERE peer_pubkey = ?5",
                        params![
                            clean_name,
                            req.message.trim(),
                            req.signature,
                            ticket_json,
                            clean_pk
                        ],
                    )?;
                }
            } else {
                tx.execute(
                    "INSERT INTO peers (peer_pubkey, alias, is_allowed, relationship, request_message, request_signature, ticket_json, last_connected_at, added_at)
                     VALUES (?1, ?2, 0, 'incoming_pending', ?3, ?4, ?5, NULL, ?6)",
                    params![
                        clean_pk,
                        clean_name,
                        req.message.trim(),
                        req.signature,
                        ticket_json,
                        now
                    ],
                )?;
                Self::replace_peer_circles_tx(&tx, &clean_pk, &["預設".to_string()])?;
            }
            tx.commit()?;
        }

        let peer = self
            .get_peer(&clean_pk)?
            .ok_or_else(|| HereonError::NotFound("無法讀取收到的好友邀請".to_string()))?;
        Ok((peer, auto_accepted))
    }

    /// 同意收到的好友邀請並分圈，正式升級為雙向好友（`accepted`）。
    pub fn accept_incoming_friend_request(
        &self,
        peer_pubkey: &str,
        alias: Option<&str>,
        circles: Option<&[String]>,
    ) -> Result<Peer> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            let exists: i64 = tx.query_row(
                "SELECT COUNT(*) FROM peers WHERE peer_pubkey = ?1",
                params![clean_pk],
                |r| r.get(0),
            )?;
            if exists == 0 {
                return Err(HereonError::NotFound("找不到該筆好友邀請".to_string()));
            }
            if let Some(new_alias) = alias.map(str::trim).filter(|s| !s.is_empty()) {
                tx.execute(
                    "UPDATE peers SET alias = ?1, is_allowed = 1, relationship = 'accepted' WHERE peer_pubkey = ?2",
                    params![new_alias, clean_pk],
                )?;
            } else {
                tx.execute(
                    "UPDATE peers SET is_allowed = 1, relationship = 'accepted' WHERE peer_pubkey = ?1",
                    params![clean_pk],
                )?;
            }
            if let Some(cs) = circles {
                Self::replace_peer_circles_tx(&tx, &clean_pk, cs)?;
            }
            tx.commit()?;
        }
        self.get_peer(&clean_pk)?
            .ok_or_else(|| HereonError::NotFound("找不到已接受的好友".to_string()))
    }

    /// 收到遠端發來的同意好友確認封包：驗簽後將 `outgoing_pending` 升級為 `accepted`。
    pub fn mark_friend_accepted_by_remote(
        &self,
        accept: &SignedFriendAccept,
    ) -> Result<Option<Peer>> {
        if !verify_friend_accept(accept) {
            return Err(HereonError::Crypto("好友同意確認簽章驗證失敗".to_string()));
        }
        let clean_pk = accept.from_pubkey.trim().to_ascii_lowercase();
        let ticket_json = serde_json::to_string(&accept.from_ticket)?;
        {
            let conn = self.lock_conn()?;
            let existing: Option<String> = conn
                .query_row(
                    "SELECT relationship FROM peers WHERE peer_pubkey = ?1",
                    params![clean_pk],
                    |r| r.get(0),
                )
                .optional()?;

            match existing.as_deref().map(RelationshipStatus::from_str_lossy) {
                Some(RelationshipStatus::Blocked) | None => return Ok(None),
                Some(
                    RelationshipStatus::OutgoingPending
                    | RelationshipStatus::IncomingPending
                    | RelationshipStatus::Accepted,
                ) => {
                    conn.execute(
                        "UPDATE peers
                         SET is_allowed = 1, relationship = 'accepted', ticket_json = ?1
                         WHERE peer_pubkey = ?2",
                        params![ticket_json, clean_pk],
                    )?;
                }
            }
        }
        self.get_peer(&clean_pk)
    }

    /// 拒絕或取消待確認的好友邀請。
    pub fn reject_or_cancel_friend_request(&self, peer_pubkey: &str) -> Result<()> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM peers WHERE peer_pubkey = ?1 AND relationship IN ('incoming_pending', 'outgoing_pending')",
            params![clean_pk],
        )?;
        Ok(())
    }

    /// 封鎖指定節點（拒絕一切連入與日後好友邀請）。
    pub fn block_peer(&self, peer_pubkey: &str, alias_opt: Option<&str>) -> Result<Peer> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let now = Utc::now().timestamp();
        let fallback_alias = alias_opt
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("已封鎖 {}", &clean_pk[..8.min(clean_pk.len())]));
        {
            let conn = self.lock_conn()?;
            conn.execute(
                "INSERT INTO peers (peer_pubkey, alias, is_allowed, relationship, request_message, request_signature, ticket_json, last_connected_at, added_at)
                 VALUES (?1, ?2, 0, 'blocked', '', '', NULL, NULL, ?3)
                 ON CONFLICT(peer_pubkey) DO UPDATE SET
                    is_allowed = 0,
                    relationship = 'blocked'",
                params![clean_pk, fallback_alias, now],
            )?;
        }
        self.get_peer(&clean_pk)?
            .ok_or_else(|| HereonError::NotFound("找不到封鎖節點".to_string()))
    }

    /// 當區網自動探索收到已知節點的新票券（更新後之 IP/Port）時，同步刷新資料庫內票券資訊。
    pub fn update_peer_ticket_if_exists(&self, peer_pubkey: &str, ticket_json: &str) -> Result<()> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE peers SET ticket_json = ?1 WHERE peer_pubkey = ?2",
            params![ticket_json, clean_pk],
        )?;
        Ok(())
    }

    fn replace_peer_circles_tx(
        tx: &rusqlite::Transaction<'_>,
        peer_pubkey: &str,
        circles: &[String],
    ) -> Result<()> {
        tx.execute(
            "DELETE FROM peer_circles WHERE peer_pubkey = ?1",
            params![peer_pubkey],
        )?;
        let effective: Vec<String> = if circles.is_empty() {
            vec!["預設".to_string()]
        } else {
            circles
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        };
        for circle in effective {
            tx.execute(
                "INSERT OR IGNORE INTO circles (name, color, sort_order) VALUES (?1, '#64748B', 99)",
                params![circle],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO peer_circles (peer_pubkey, circle_name) VALUES (?1, ?2)",
                params![peer_pubkey, circle],
            )?;
        }
        Ok(())
    }

    /// 更新好友的允許／封鎖狀態、暱稱或分圈。
    pub fn update_peer(
        &self,
        peer_pubkey: &str,
        alias: Option<&str>,
        circles: Option<&[String]>,
        is_allowed: Option<bool>,
    ) -> Result<Peer> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            let exists: i64 = tx.query_row(
                "SELECT COUNT(*) FROM peers WHERE peer_pubkey = ?1",
                params![clean_pk],
                |r| r.get(0),
            )?;
            if exists == 0 {
                return Err(HereonError::NotFound("找不到指定的好友節點".to_string()));
            }
            if let Some(new_alias) = alias {
                let trimmed = new_alias.trim();
                if !trimmed.is_empty() {
                    tx.execute(
                        "UPDATE peers SET alias = ?1 WHERE peer_pubkey = ?2",
                        params![trimmed, clean_pk],
                    )?;
                }
            }
            if let Some(allowed) = is_allowed {
                let rel = if allowed { "accepted" } else { "blocked" };
                tx.execute(
                    "UPDATE peers SET is_allowed = ?1, relationship = ?2 WHERE peer_pubkey = ?3",
                    params![if allowed { 1 } else { 0 }, rel, clean_pk],
                )?;
            }
            if let Some(new_circles) = circles {
                Self::replace_peer_circles_tx(&tx, &clean_pk, new_circles)?;
            }
            tx.commit()?;
        }
        self.get_peer(&clean_pk)?
            .ok_or_else(|| HereonError::NotFound("找不到好友".to_string()))
    }

    /// 記錄好友最後連線時間與最新票券。
    pub fn touch_peer_connected(
        &self,
        peer_pubkey: &str,
        ticket_json: Option<&str>,
    ) -> Result<()> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let now = Utc::now().timestamp();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE peers
             SET last_connected_at = ?1,
                 ticket_json = COALESCE(?2, ticket_json)
             WHERE peer_pubkey = ?3",
            params![now, ticket_json, clean_pk],
        )?;
        Ok(())
    }

    /// 檢查遠端節點是否為「已互相確認且未封鎖」的正式好友。
    pub fn is_peer_allowed(&self, peer_pubkey: &str) -> Result<bool> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let conn = self.lock_conn()?;
        let allowed: Option<(i64, String)> = conn
            .query_row(
                "SELECT is_allowed, relationship FROM peers WHERE peer_pubkey = ?1",
                params![clean_pk],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(matches!(allowed, Some((1, rel)) if RelationshipStatus::from_str_lossy(&rel) == RelationshipStatus::Accepted))
    }

    /// 檢查遠端節點是否處於明確封鎖狀態（拒收任何連線與邀請）。
    pub fn is_peer_blocked(&self, peer_pubkey: &str) -> Result<bool> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let conn = self.lock_conn()?;
        let row: Option<(i64, String)> = conn
            .query_row(
                "SELECT is_allowed, relationship FROM peers WHERE peer_pubkey = ?1",
                params![clean_pk],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(match row {
            Some((allowed, rel)) => {
                let status = RelationshipStatus::from_str_lossy(&rel);
                status == RelationshipStatus::Blocked || (status == RelationshipStatus::Accepted && allowed == 0)
            }
            None => false,
        })
    }

    /// 讀取單一好友詳情。
    pub fn get_peer(&self, peer_pubkey: &str) -> Result<Option<Peer>> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let conn = self.lock_conn()?;
        let peer_opt = conn
            .query_row(
                "SELECT peer_pubkey, alias, is_allowed, relationship, request_message, request_signature, ticket_json, profile_json, last_connected_at, added_at
                 FROM peers WHERE peer_pubkey = ?1",
                params![clean_pk],
                |r| {
                    let rel_str: String = r.get(3)?;
                    let profile_raw: Option<String> = r.get(7)?;
                    let profile = profile_raw
                        .as_deref()
                        .and_then(|s| serde_json::from_str::<ProfileDetails>(s).ok())
                        .filter(|p| p != &ProfileDetails::default());
                    Ok(Peer {
                        peer_pubkey: r.get(0)?,
                        alias: r.get(1)?,
                        circles: Vec::new(),
                        is_allowed: r.get::<_, i64>(2)? == 1,
                        relationship: RelationshipStatus::from_str_lossy(&rel_str),
                        request_message: r.get(4)?,
                        request_signature: r.get(5)?,
                        ticket_json: r.get(6)?,
                        profile,
                        last_connected_at: r.get(8)?,
                        added_at: r.get(9)?,
                    })
                },
            )
            .optional()?;

        if let Some(mut peer) = peer_opt {
            let mut stmt = conn.prepare(
                "SELECT circle_name FROM peer_circles WHERE peer_pubkey = ?1 ORDER BY circle_name ASC",
            )?;
            let circles = stmt
                .query_map(params![clean_pk], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            peer.circles = circles;
            Ok(Some(peer))
        } else {
            Ok(None)
        }
    }

    /// 列出所有好友與待確認邀請。
    pub fn list_peers(&self) -> Result<Vec<Peer>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT peer_pubkey, alias, is_allowed, relationship, request_message, request_signature, ticket_json, profile_json, last_connected_at, added_at
             FROM peers ORDER BY added_at DESC",
        )?;
        let mut peers: Vec<Peer> = stmt
            .query_map([], |r| {
                let rel_str: String = r.get(3)?;
                let profile_raw: Option<String> = r.get(7)?;
                let profile = profile_raw
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<ProfileDetails>(s).ok())
                    .filter(|p| p != &ProfileDetails::default());
                Ok(Peer {
                    peer_pubkey: r.get(0)?,
                    alias: r.get(1)?,
                    circles: Vec::new(),
                    is_allowed: r.get::<_, i64>(2)? == 1,
                    relationship: RelationshipStatus::from_str_lossy(&rel_str),
                    request_message: r.get(4)?,
                    request_signature: r.get(5)?,
                    ticket_json: r.get(6)?,
                    profile,
                    last_connected_at: r.get(8)?,
                    added_at: r.get(9)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut circle_map: HashMap<String, Vec<String>> = HashMap::new();
        let mut cstmt =
            conn.prepare("SELECT peer_pubkey, circle_name FROM peer_circles ORDER BY circle_name ASC")?;
        let crows = cstmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in crows {
            let (pk, cname) = row?;
            circle_map.entry(pk).or_default().push(cname);
        }

        for p in &mut peers {
            if let Some(cs) = circle_map.remove(&p.peer_pubkey) {
                p.circles = cs;
            } else {
                p.circles = vec!["預設".to_string()];
            }
        }
        Ok(peers)
    }

    /// 寫入好友同步過來的公開個人基本資料（隱藏欄位已先於傳送端抹除）。
    pub fn update_peer_profile(
        &self,
        peer_pubkey: &str,
        display_name: Option<&str>,
        profile: &ProfileDetails,
    ) -> Result<()> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let sanitized = profile.sanitized_for_friends();
        let json = serde_json::to_string(&sanitized)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE peers SET profile_json = ?1 WHERE peer_pubkey = ?2",
            params![json, clean_pk],
        )?;
        if let Some(name) = display_name.map(str::trim).filter(|s| !s.is_empty()) {
            // 若目前暱稱尚未特別修改或為空時可順便更新空白暱稱（保留使用者自訂備註）
            conn.execute(
                "UPDATE peers SET alias = ?1 WHERE peer_pubkey = ?2 AND trim(alias) = ''",
                params![name, clean_pk],
            )?;
        }
        Ok(())
    }

    /// 刪除好友並移除分圈關聯。
    pub fn delete_peer(&self, peer_pubkey: &str) -> Result<()> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM peers WHERE peer_pubkey = ?1", params![clean_pk])?;
        Ok(())
    }

    fn store_media_blob(
        &self,
        post_id: &str,
        file_name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<MediaAsset> {
        let media_id = Uuid::new_v4().to_string();
        let media_type = if mime_type.starts_with("video/") {
            "video"
        } else if mime_type.starts_with("image/") {
            "image"
        } else {
            return Err(HereonError::InvalidInput(format!(
                "不支援的媒體類型：{mime_type}（僅支援相片與影片格式）"
            )));
        };

        let ext = Path::new(file_name)
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s.len() <= 8 && s.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or_else(|| {
                if media_type == "video" {
                    "mp4".to_string()
                } else {
                    "jpg".to_string()
                }
            });

        let rel_path = format!("media/{media_id}.{ext}");
        let full_path = self.data_dir.join(&rel_path);
        std::fs::write(&full_path, bytes)?;
        let file_hash = sha256_hex(bytes);

        Ok(MediaAsset {
            media_id,
            post_id: post_id.to_string(),
            media_type: media_type.to_string(),
            mime_type: mime_type.to_string(),
            file_name: file_name.to_string(),
            local_path: rel_path,
            file_hash,
            size_bytes: bytes.len() as u64,
        })
    }

    /// 儲存本人發布的圖片或影片至 `data/media/`，並回傳索引結構（尚未綁定 `post_id` 前先暫填）。
    pub fn save_local_media(
        &self,
        post_id: &str,
        file_name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<MediaAsset> {
        self.store_media_blob(post_id, file_name, mime_type, bytes)
    }

    /// 儲存留言附加的圖片或影片至 `data/media/`。
    pub fn save_comment_media(
        &self,
        post_id: &str,
        file_name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<MediaAsset> {
        self.store_media_blob(post_id, file_name, mime_type, bytes)
    }

    /// 簽署並寫入本人新貼文（預設僅限好友可見）。
    pub fn create_local_post(
        &self,
        signing_key: &SigningKey,
        author_name: &str,
        post_id_override: Option<String>,
        content_text: &str,
        links: Vec<LinkItem>,
        media_assets: Vec<MediaAsset>,
    ) -> Result<Post> {
        self.create_local_post_with_visibility(
            signing_key,
            author_name,
            post_id_override,
            content_text,
            links,
            media_assets,
            "friends",
        )
    }

    /// 簽署並寫入本人新貼文，可指定可見性（`"friends"` 或 `"public"`），自動擷取網址超連結與 `#標籤`。
    #[allow(clippy::too_many_arguments)]
    pub fn create_local_post_with_visibility(
        &self,
        signing_key: &SigningKey,
        author_name: &str,
        post_id_override: Option<String>,
        content_text: &str,
        links: Vec<LinkItem>,
        mut media_assets: Vec<MediaAsset>,
        visibility: &str,
    ) -> Result<Post> {
        let post_id = post_id_override.unwrap_or_else(|| Uuid::new_v4().to_string());
        for m in &mut media_assets {
            m.post_id = post_id.clone();
        }
        let author_pubkey = pubkey_hex(signing_key);
        let created_at = Utc::now().timestamp();
        let vis = if visibility == "public" {
            "public".to_string()
        } else {
            "friends".to_string()
        };
        let tags = extract_hashtags_from_text(content_text);
        let merged_links = merge_links_with_extracted(links, content_text);

        let mut post = Post {
            post_id: post_id.clone(),
            author_pubkey,
            author_name: author_name.to_string(),
            content_text: content_text.to_string(),
            links: merged_links,
            media: media_assets,
            created_at,
            signature: String::new(),
            visibility: vis,
            tags,
            updated_at: 0,
            source: PostSource::Local,
        };
        post.signature = sign_post(signing_key, &post);

        let links_json = serde_json::to_string(&post.links)?;
        let tags_json = serde_json::to_string(&post.tags)?;
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO posts (post_id, author_pubkey, author_name, content_text, links_json, created_at, signature, is_local, visibility, tags_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9, 0)",
            params![
                post.post_id,
                post.author_pubkey,
                post.author_name,
                post.content_text,
                links_json,
                post.created_at,
                post.signature,
                post.visibility,
                tags_json
            ],
        )?;

        for m in &post.media {
            tx.execute(
                "INSERT INTO media_assets (media_id, post_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes, is_local)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1)",
                params![
                    m.media_id,
                    post.post_id,
                    m.media_type,
                    m.mime_type,
                    m.file_name,
                    m.local_path,
                    m.file_hash,
                    m.size_bytes as i64
                ],
            )?;
        }
        tx.commit()?;

        Ok(post)
    }

    /// 由發布本人編輯已發佈的貼文內容與可見性，自動重算超連結／標籤並重新簽章。
    pub fn edit_local_post(
        &self,
        signing_key: &SigningKey,
        post_id: &str,
        new_content_text: &str,
        visibility_opt: Option<&str>,
    ) -> Result<Post> {
        let my_pubkey = pubkey_hex(signing_key);
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;

        let existing = tx
            .query_row(
                "SELECT post_id, author_pubkey, author_name, content_text, links_json, created_at, signature, is_local, visibility, tags_json, updated_at
                 FROM posts WHERE post_id = ?1",
                params![post_id],
                Self::map_post_row,
            )
            .optional()?;
        let Some(mut post) = existing else {
            return Err(HereonError::NotFound("找不到欲編輯的貼文".to_string()));
        };
        if post.author_pubkey != my_pubkey || post.source != PostSource::Local {
            return Err(HereonError::Auth("只有發佈本人可以編輯這則貼文".to_string()));
        }

        let clean_text = new_content_text.trim();
        let next_vis = match visibility_opt {
            Some("public") => "public".to_string(),
            Some("friends") => "friends".to_string(),
            _ => post.visibility.clone(),
        };

        // 載入原有媒體資產
        let mut media_stmt = tx.prepare(
            "SELECT media_id, post_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes
             FROM media_assets WHERE post_id = ?1",
        )?;
        let media = media_stmt
            .query_map(params![post_id], |r| {
                Ok(MediaAsset {
                    media_id: r.get(0)?,
                    post_id: r.get(1)?,
                    media_type: r.get(2)?,
                    mime_type: r.get(3)?,
                    file_name: r.get(4)?,
                    local_path: r.get(5)?,
                    file_hash: r.get(6)?,
                    size_bytes: r.get::<_, i64>(7)? as u64,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(media_stmt);

        if clean_text.is_empty() && media.is_empty() {
            return Err(HereonError::InvalidInput("貼文內容不可為空".to_string()));
        }

        let now = Utc::now().timestamp();
        let next_updated = now.max(post.updated_at + 1).max(post.created_at + 1);
        post.content_text = clean_text.to_string();
        post.visibility = next_vis;
        post.tags = extract_hashtags_from_text(clean_text);
        post.links = extract_links_from_text(clean_text);
        post.media = media;
        post.updated_at = next_updated;
        post.signature = sign_post(signing_key, &post);

        let links_json = serde_json::to_string(&post.links)?;
        let tags_json = serde_json::to_string(&post.tags)?;
        tx.execute(
            "UPDATE posts
             SET content_text = ?1, links_json = ?2, visibility = ?3, tags_json = ?4, updated_at = ?5, signature = ?6
             WHERE post_id = ?7 AND is_local = 1",
            params![
                post.content_text,
                links_json,
                post.visibility,
                tags_json,
                post.updated_at,
                post.signature,
                post.post_id
            ],
        )?;
        tx.commit()?;
        Ok(post)
    }

    /// 檢查指定貼文是否已被墓碑標記為永久刪除。
    pub fn is_post_tombstoned(&self, post_id: &str) -> Result<bool> {
        let conn = self.lock_conn()?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM tombstones WHERE post_id = ?1",
            params![post_id],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    /// 僅在本機閱讀快取模式啟用時呼叫：驗簽後將好友貼文暫存於本機 SQLite（支援編輯覆寫）。
    pub fn upsert_cached_peer_post(&self, post: &Post) -> Result<bool> {
        if !verify_post(post) {
            return Err(HereonError::Crypto("遠端貼文 Ed25519 數位簽章驗證失敗".to_string()));
        }
        if self.is_post_tombstoned(&post.post_id)? {
            return Ok(false);
        }

        let links_json = serde_json::to_string(&post.links)?;
        let tags_json = serde_json::to_string(&post.tags)?;
        let vis = if post.visibility == "public" {
            "public"
        } else {
            "friends"
        };
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;

        let existing: Option<(i64, String, i64)> = tx
            .query_row(
                "SELECT is_local, author_pubkey, updated_at FROM posts WHERE post_id = ?1",
                params![post.post_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((is_local, prev_author, prev_updated)) = existing
            && (is_local == 1 || prev_author != post.author_pubkey || prev_updated > post.updated_at) {
                return Ok(false);
            }

        tx.execute(
            "INSERT OR REPLACE INTO posts (post_id, author_pubkey, author_name, content_text, links_json, created_at, signature, is_local, visibility, tags_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9, ?10)",
            params![
                post.post_id,
                post.author_pubkey,
                post.author_name,
                post.content_text,
                links_json,
                post.created_at,
                post.signature,
                vis,
                tags_json,
                post.updated_at
            ],
        )?;

        for m in &post.media {
            // 若尚未下載檔案，local_path 先保留空字串，下載後再更新
            let existing_path: Option<String> = tx
                .query_row(
                    "SELECT local_path FROM media_assets WHERE media_id = ?1",
                    params![m.media_id],
                    |r| r.get(0),
                )
                .optional()?;
            let local_path = existing_path.unwrap_or_default();
            tx.execute(
                "INSERT OR REPLACE INTO media_assets (media_id, post_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes, is_local)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
                params![
                    m.media_id,
                    post.post_id,
                    m.media_type,
                    m.mime_type,
                    m.file_name,
                    local_path,
                    m.file_hash,
                    m.size_bytes as i64
                ],
            )?;
        }

        tx.commit()?;
        Ok(true)
    }

    /// 在本機閱讀快取模式下儲存好友媒體檔案（強制校驗 SHA-256），寫入獨立 `data/peer_cache/` 目錄。
    pub fn save_cached_peer_media(&self, asset: &MediaAsset, bytes: &[u8]) -> Result<PathBuf> {
        let actual = sha256_hex(bytes);
        if actual != asset.file_hash {
            return Err(HereonError::Crypto(format!(
                "遠端媒體 SHA-256 校驗不符：預期 {}，實得 {}",
                asset.file_hash, actual
            )));
        }
        let ext = Path::new(&asset.file_name)
            .extension()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty() && s.len() <= 8)
            .unwrap_or("bin");
        let rel_path = format!("peer_cache/{}.{ext}", asset.media_id);
        let full_path = self.data_dir.join(&rel_path);
        std::fs::write(&full_path, bytes)?;

        let conn = self.lock_conn()?;
        let changed = conn.execute(
            "UPDATE media_assets SET local_path = ?1 WHERE media_id = ?2 AND is_local = 0",
            params![rel_path, asset.media_id],
        )?;
        if changed == 0 {
            conn.execute(
                "UPDATE comment_media_assets SET local_path = ?1 WHERE media_id = ?2 AND is_local = 0",
                params![rel_path, asset.media_id],
            )?;
        }
        Ok(full_path)
    }

    /// 本人刪除貼文：產生簽章刪文墓碑並刪除 SQLite 紀錄與本機實體媒體檔。
    pub fn delete_local_post_with_tombstone(
        &self,
        signing_key: &SigningKey,
        post_id: &str,
    ) -> Result<PostTombstone> {
        let my_pubkey = pubkey_hex(signing_key);
        let deleted_at = Utc::now().timestamp();
        let mut tombstone = PostTombstone {
            post_id: post_id.to_string(),
            author_pubkey: my_pubkey.clone(),
            deleted_at,
            signature: String::new(),
        };
        tombstone.signature = sign_tombstone(signing_key, &tombstone);

        let media_paths: Vec<String>;
        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;

            let author: Option<(String, i64)> = tx
                .query_row(
                    "SELECT author_pubkey, is_local FROM posts WHERE post_id = ?1",
                    params![post_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;

            let Some((post_author, is_local)) = author else {
                return Err(HereonError::NotFound("找不到欲刪除的貼文".to_string()));
            };
            if post_author != my_pubkey || is_local != 1 {
                return Err(HereonError::Auth("僅原作者本人有權簽章刪除該貼文".to_string()));
            }

            {
                let mut stmt = tx.prepare(
                    "SELECT local_path FROM media_assets WHERE post_id = ?1 AND local_path != ''",
                )?;
                media_paths = stmt
                    .query_map(params![post_id], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
            }

            tx.execute("DELETE FROM comments WHERE post_id = ?1", params![post_id])?;
            tx.execute("DELETE FROM reactions WHERE post_id = ?1", params![post_id])?;
            tx.execute("DELETE FROM posts WHERE post_id = ?1", params![post_id])?;
            tx.execute(
                "INSERT OR REPLACE INTO tombstones (post_id, author_pubkey, deleted_at, signature)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    tombstone.post_id,
                    tombstone.author_pubkey,
                    tombstone.deleted_at,
                    tombstone.signature
                ],
            )?;
            tx.commit()?;
        }

        for rel in media_paths {
            let full = self.data_dir.join(rel);
            let _ = std::fs::remove_file(full);
        }

        Ok(tombstone)
    }

    /// 套用遠端好友傳來的簽章刪文墓碑：驗簽後徹底抹除本機快取中的貼文、互動與檔案。
    pub fn apply_remote_tombstone(&self, tombstone: &PostTombstone) -> Result<bool> {
        if !verify_tombstone(tombstone) {
            return Err(HereonError::Crypto("刪文墓碑簽章驗證失敗".to_string()));
        }

        let media_paths: Vec<String>;
        let deleted: bool;
        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;

            tx.execute(
                "INSERT OR IGNORE INTO tombstones (post_id, author_pubkey, deleted_at, signature)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    tombstone.post_id,
                    tombstone.author_pubkey,
                    tombstone.deleted_at,
                    tombstone.signature
                ],
            )?;

            let existing_author: Option<String> = tx
                .query_row(
                    "SELECT author_pubkey FROM posts WHERE post_id = ?1 AND is_local = 0",
                    params![tombstone.post_id],
                    |r| r.get(0),
                )
                .optional()?;

            if existing_author.as_deref() == Some(tombstone.author_pubkey.as_str()) {
                {
                    let mut stmt = tx.prepare(
                        "SELECT local_path FROM media_assets WHERE post_id = ?1 AND local_path != ''",
                    )?;
                    media_paths = stmt
                        .query_map(params![tombstone.post_id], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                }
                tx.execute(
                    "DELETE FROM comments WHERE post_id = ?1",
                    params![tombstone.post_id],
                )?;
                tx.execute(
                    "DELETE FROM reactions WHERE post_id = ?1",
                    params![tombstone.post_id],
                )?;
                tx.execute(
                    "DELETE FROM posts WHERE post_id = ?1 AND is_local = 0",
                    params![tombstone.post_id],
                )?;
                deleted = true;
            } else {
                media_paths = Vec::new();
                deleted = false;
            }
            tx.commit()?;
        }

        for rel in media_paths {
            let full = self.data_dir.join(rel);
            let _ = std::fs::remove_file(full);
        }

        Ok(deleted)
    }

    /// 一鍵徹底清空所有好友快取貼文、互動紀錄與 `data/peer_cache/` 媒體檔案（不影響本人貼文）。
    pub fn clear_all_peer_cache(&self) -> Result<usize> {
        let removed_count: usize;
        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            tx.execute("DELETE FROM comments WHERE is_local = 0", [])?;
            tx.execute("DELETE FROM reactions WHERE is_local = 0", [])?;
            removed_count = tx.execute("DELETE FROM posts WHERE is_local = 0", [])?;
            tx.commit()?;
        }

        if self.peer_cache_dir.exists() {
            for entry in std::fs::read_dir(&self.peer_cache_dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.is_file() {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        Ok(removed_count)
    }

    /// 建立並簽署本人純文字留言回覆（相容既有介面）。
    pub fn create_local_comment(
        &self,
        signing_key: &SigningKey,
        author_name: &str,
        post_id: &str,
        content_text: &str,
    ) -> Result<Comment> {
        self.create_local_comment_rich(
            signing_key,
            author_name,
            post_id,
            content_text,
            Vec::new(),
            Vec::new(),
        )
    }

    /// 建立並簽署支援超連結與圖片／影片附件之本人留言。
    pub fn create_local_comment_rich(
        &self,
        signing_key: &SigningKey,
        author_name: &str,
        post_id: &str,
        content_text: &str,
        links: Vec<LinkItem>,
        mut media_assets: Vec<MediaAsset>,
    ) -> Result<Comment> {
        let trimmed = content_text.trim();
        if trimmed.is_empty() && links.is_empty() && media_assets.is_empty() {
            return Err(HereonError::InvalidInput("請輸入留言內容、表情或相片影片".to_string()));
        }
        let comment_id = Uuid::new_v4().to_string();
        for m in &mut media_assets {
            m.post_id = post_id.to_string();
        }
        let merged_links = merge_links_with_extracted(links, trimmed);
        let mut comment = Comment {
            comment_id: comment_id.clone(),
            post_id: post_id.to_string(),
            author_pubkey: pubkey_hex(signing_key),
            author_name: author_name.to_string(),
            content_text: trimmed.to_string(),
            links: merged_links,
            media: media_assets,
            created_at: Utc::now().timestamp(),
            updated_at: 0,
            signature: String::new(),
        };
        comment.signature = sign_comment(signing_key, &comment);

        let links_json = serde_json::to_string(&comment.links)?;
        let media_json = serde_json::to_string(&comment.media)?;
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO comments (comment_id, post_id, author_pubkey, author_name, content_text, links_json, media_json, created_at, updated_at, signature, is_local)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, 1)",
            params![
                comment.comment_id,
                comment.post_id,
                comment.author_pubkey,
                comment.author_name,
                comment.content_text,
                links_json,
                media_json,
                comment.created_at,
                comment.signature
            ],
        )?;
        for m in &comment.media {
            tx.execute(
                "INSERT INTO comment_media_assets (media_id, comment_id, post_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes, is_local)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1)",
                params![
                    m.media_id,
                    comment.comment_id,
                    comment.post_id,
                    m.media_type,
                    m.mime_type,
                    m.file_name,
                    m.local_path,
                    m.file_hash,
                    m.size_bytes as i64
                ],
            )?;
        }
        tx.commit()?;
        Ok(comment)
    }

    /// 編輯本人已發佈的留言文字，重新擷取超連結並更新簽章。
    pub fn edit_local_comment(
        &self,
        signing_key: &SigningKey,
        comment_id: &str,
        new_content_text: &str,
    ) -> Result<Comment> {
        let my_pubkey = pubkey_hex(signing_key);
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        let row = tx
            .query_row(
                "SELECT comment_id, post_id, author_pubkey, author_name, content_text, links_json, media_json, created_at, updated_at, signature
                 FROM comments WHERE comment_id = ?1",
                params![comment_id],
                Self::map_comment_row,
            )
            .optional()?;
        let Some(mut comment) = row else {
            return Err(HereonError::NotFound("找不到欲編輯的留言".to_string()));
        };
        if comment.author_pubkey != my_pubkey {
            return Err(HereonError::Auth("只有留言本人可以編輯這則留言".to_string()));
        }

        let trimmed = new_content_text.trim();
        if trimmed.is_empty() && comment.media.is_empty() {
            return Err(HereonError::InvalidInput("留言內容不可為空".to_string()));
        }
        let now = Utc::now().timestamp();
        comment.content_text = trimmed.to_string();
        comment.links = extract_links_from_text(trimmed);
        comment.updated_at = now.max(comment.updated_at + 1).max(comment.created_at + 1);
        comment.signature = sign_comment(signing_key, &comment);

        let links_json = serde_json::to_string(&comment.links)?;
        tx.execute(
            "UPDATE comments SET content_text = ?1, links_json = ?2, updated_at = ?3, signature = ?4 WHERE comment_id = ?5",
            params![
                comment.content_text,
                links_json,
                comment.updated_at,
                comment.signature,
                comment.comment_id
            ],
        )?;
        tx.commit()?;
        Ok(comment)
    }

    /// 檢查留言是否已被簽章墓碑永久刪除。
    pub fn is_comment_tombstoned(&self, comment_id: &str) -> Result<bool> {
        let conn = self.lock_conn()?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM comment_tombstones WHERE comment_id = ?1",
            params![comment_id],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    /// 刪除本人發佈的留言，產生簽章刪除墓碑並清除附件與表情。
    pub fn delete_local_comment_with_tombstone(
        &self,
        signing_key: &SigningKey,
        comment_id: &str,
    ) -> Result<CommentTombstone> {
        let my_pubkey = pubkey_hex(signing_key);
        let media_paths: Vec<String>;
        let tombstone: CommentTombstone;
        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            let row: Option<(String, String)> = tx
                .query_row(
                    "SELECT post_id, author_pubkey FROM comments WHERE comment_id = ?1",
                    params![comment_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((post_id, author_pubkey)) = row else {
                return Err(HereonError::NotFound("找不到欲刪除的留言".to_string()));
            };
            if author_pubkey != my_pubkey {
                return Err(HereonError::Auth("只有留言本人可以刪除這則留言".to_string()));
            }
            {
                let mut stmt = tx.prepare(
                    "SELECT local_path FROM comment_media_assets WHERE comment_id = ?1 AND local_path != ''",
                )?;
                media_paths = stmt
                    .query_map(params![comment_id], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
            }
            let deleted_at = Utc::now().timestamp();
            let mut t = CommentTombstone {
                comment_id: comment_id.to_string(),
                post_id,
                author_pubkey: my_pubkey,
                deleted_at,
                signature: String::new(),
            };
            t.signature = sign_comment_tombstone(signing_key, &t);
            tombstone = t;

            let reaction_target = format!("comment:{comment_id}");
            tx.execute("DELETE FROM reactions WHERE post_id = ?1", params![reaction_target])?;
            tx.execute(
                "DELETE FROM comment_media_assets WHERE comment_id = ?1",
                params![comment_id],
            )?;
            tx.execute("DELETE FROM comments WHERE comment_id = ?1", params![comment_id])?;
            tx.execute(
                "INSERT OR REPLACE INTO comment_tombstones (comment_id, post_id, author_pubkey, deleted_at, signature)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    tombstone.comment_id,
                    tombstone.post_id,
                    tombstone.author_pubkey,
                    tombstone.deleted_at,
                    tombstone.signature
                ],
            )?;
            tx.commit()?;
        }
        for rel in media_paths {
            let _ = std::fs::remove_file(self.data_dir.join(rel));
        }
        Ok(tombstone)
    }

    /// 套用遠端好友傳來的留言刪除墓碑。
    pub fn apply_remote_comment_tombstone(&self, tombstone: &CommentTombstone) -> Result<bool> {
        if !verify_comment_tombstone(tombstone) {
            return Err(HereonError::Crypto("刪除留言墓碑簽章驗證失敗".to_string()));
        }
        let media_paths: Vec<String>;
        let deleted: bool;
        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT OR IGNORE INTO comment_tombstones (comment_id, post_id, author_pubkey, deleted_at, signature)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    tombstone.comment_id,
                    tombstone.post_id,
                    tombstone.author_pubkey,
                    tombstone.deleted_at,
                    tombstone.signature
                ],
            )?;
            let existing_author: Option<String> = tx
                .query_row(
                    "SELECT author_pubkey FROM comments WHERE comment_id = ?1",
                    params![tombstone.comment_id],
                    |r| r.get(0),
                )
                .optional()?;
            if existing_author.as_deref() == Some(tombstone.author_pubkey.as_str()) {
                {
                    let mut stmt = tx.prepare(
                        "SELECT local_path FROM comment_media_assets WHERE comment_id = ?1 AND local_path != ''",
                    )?;
                    media_paths = stmt
                        .query_map(params![tombstone.comment_id], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                }
                let reaction_target = format!("comment:{}", tombstone.comment_id);
                tx.execute("DELETE FROM reactions WHERE post_id = ?1", params![reaction_target])?;
                tx.execute(
                    "DELETE FROM comment_media_assets WHERE comment_id = ?1",
                    params![tombstone.comment_id],
                )?;
                tx.execute(
                    "DELETE FROM comments WHERE comment_id = ?1",
                    params![tombstone.comment_id],
                )?;
                deleted = true;
            } else {
                media_paths = Vec::new();
                deleted = false;
            }
            tx.commit()?;
        }
        for rel in media_paths {
            let _ = std::fs::remove_file(self.data_dir.join(rel));
        }
        Ok(deleted)
    }

    /// 儲存遠端同步而來且通過驗簽的留言回覆（支援編輯覆寫與媒體索引寫入）。
    pub fn upsert_comment(&self, comment: &Comment, is_local: bool) -> Result<()> {
        if !verify_comment(comment) {
            return Err(HereonError::Crypto("留言簽章驗證失敗".to_string()));
        }
        if self.is_comment_tombstoned(&comment.comment_id)? {
            return Ok(());
        }
        let links_json = serde_json::to_string(&comment.links)?;
        let media_json = serde_json::to_string(&comment.media)?;
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        let existing: Option<(String, i64)> = tx
            .query_row(
                "SELECT author_pubkey, updated_at FROM comments WHERE comment_id = ?1",
                params![comment.comment_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((prev_author, prev_updated)) = existing
            && (prev_author != comment.author_pubkey || prev_updated > comment.updated_at) {
                return Ok(());
            }
        tx.execute(
            "INSERT OR REPLACE INTO comments (comment_id, post_id, author_pubkey, author_name, content_text, links_json, media_json, created_at, updated_at, signature, is_local)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                comment.comment_id,
                comment.post_id,
                comment.author_pubkey,
                comment.author_name,
                comment.content_text,
                links_json,
                media_json,
                comment.created_at,
                comment.updated_at,
                comment.signature,
                if is_local { 1 } else { 0 }
            ],
        )?;
        for m in &comment.media {
            let existing_path: Option<String> = tx
                .query_row(
                    "SELECT local_path FROM comment_media_assets WHERE media_id = ?1",
                    params![m.media_id],
                    |r| r.get(0),
                )
                .optional()?;
            let local_path = existing_path.unwrap_or_default();
            tx.execute(
                "INSERT OR REPLACE INTO comment_media_assets (media_id, comment_id, post_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes, is_local)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    m.media_id,
                    comment.comment_id,
                    comment.post_id,
                    m.media_type,
                    m.mime_type,
                    m.file_name,
                    local_path,
                    m.file_hash,
                    m.size_bytes as i64,
                    if is_local { 1 } else { 0 }
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// 切換本人對某個目標（貼文 `post_id` 或留言 `comment:{comment_id}`）的唯一心情圖示（同人僅保留 1 種）。
    pub fn toggle_local_reaction(
        &self,
        signing_key: &SigningKey,
        post_id: &str,
        emoji: &str,
    ) -> Result<Reaction> {
        let clean_emoji = emoji.trim();
        if clean_emoji.is_empty() {
            return Err(HereonError::InvalidInput("表情符號不可為空".to_string()));
        }
        let author_pubkey = pubkey_hex(signing_key);
        // 確定性 ID 不包含 emoji，確保同一個人對同一則貼文／留言永遠只有一筆狀態
        let reaction_id = format!("{post_id}:{author_pubkey}");

        let (prev_emoji, prev_active, prev_updated): (Option<String>, Option<i64>, i64) = {
            let conn = self.lock_conn()?;
            let row = conn
                .query_row(
                    "SELECT emoji, active, updated_at FROM reactions
                     WHERE post_id = ?1 AND author_pubkey = ?2
                     ORDER BY updated_at DESC, rowid DESC LIMIT 1",
                    params![post_id, author_pubkey],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
                )
                .optional()?;
            match row {
                Some((em, act, ts)) => (Some(em), Some(act), ts),
                None => (None, None, 0),
            }
        };

        let same_and_active = prev_active == Some(1) && prev_emoji.as_deref() == Some(clean_emoji);
        let next_active = !same_and_active;
        let updated_at = Utc::now().timestamp().max(prev_updated + 1);

        let mut reaction = Reaction {
            reaction_id: reaction_id.clone(),
            post_id: post_id.to_string(),
            author_pubkey: author_pubkey.clone(),
            emoji: clean_emoji.to_string(),
            active: next_active,
            updated_at,
            signature: String::new(),
        };
        reaction.signature = sign_reaction(signing_key, &reaction);

        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM reactions WHERE post_id = ?1 AND author_pubkey = ?2",
            params![post_id, author_pubkey],
        )?;
        tx.execute(
            "INSERT INTO reactions (reaction_id, post_id, author_pubkey, emoji, active, updated_at, signature, is_local)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)",
            params![
                reaction.reaction_id,
                reaction.post_id,
                reaction.author_pubkey,
                reaction.emoji,
                if reaction.active { 1 } else { 0 },
                reaction.updated_at,
                reaction.signature
            ],
        )?;
        tx.commit()?;
        Ok(reaction)
    }

    /// 儲存遠端同步而來且通過驗簽的心情狀態（以同作者最新時間戳覆寫，確保單人僅一種心情）。
    pub fn upsert_reaction(&self, reaction: &Reaction, is_local: bool) -> Result<()> {
        if !verify_reaction(reaction) {
            return Err(HereonError::Crypto("表情回饋簽章驗證失敗".to_string()));
        }
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        let existing_ts: Option<i64> = tx
            .query_row(
                "SELECT MAX(updated_at) FROM reactions WHERE post_id = ?1 AND author_pubkey = ?2",
                params![reaction.post_id, reaction.author_pubkey],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if existing_ts.is_some_and(|ts| ts > reaction.updated_at) {
            return Ok(());
        }
        tx.execute(
            "DELETE FROM reactions WHERE post_id = ?1 AND author_pubkey = ?2",
            params![reaction.post_id, reaction.author_pubkey],
        )?;
        tx.execute(
            "INSERT INTO reactions (reaction_id, post_id, author_pubkey, emoji, active, updated_at, signature, is_local)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                reaction.reaction_id,
                reaction.post_id,
                reaction.author_pubkey,
                reaction.emoji,
                if reaction.active { 1 } else { 0 },
                reaction.updated_at,
                reaction.signature,
                if is_local { 1 } else { 0 }
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 讀取儲存於 SQLite 的貼文（可選僅本地或含快取），嚴格排除 `is_allowed = 0` 之封鎖好友。
    pub fn list_persisted_posts(&self, include_cached: bool, limit: usize) -> Result<Vec<Post>> {
        let conn = self.lock_conn()?;
        let sql = if include_cached {
            "SELECT p.post_id, p.author_pubkey, p.author_name, p.content_text, p.links_json, p.created_at, p.signature, p.is_local, p.visibility, p.tags_json, p.updated_at
             FROM posts p
             LEFT JOIN peers f ON p.author_pubkey = f.peer_pubkey
             WHERE p.is_local = 1 OR (f.relationship = 'accepted' AND f.is_allowed = 1)
             ORDER BY p.created_at DESC
             LIMIT ?1"
        } else {
            "SELECT p.post_id, p.author_pubkey, p.author_name, p.content_text, p.links_json, p.created_at, p.signature, p.is_local, p.visibility, p.tags_json, p.updated_at
             FROM posts p
             WHERE p.is_local = 1
             ORDER BY p.created_at DESC
             LIMIT ?1"
        };

        let mut stmt = conn.prepare(sql)?;
        let mut posts = stmt
            .query_map(params![limit as i64], Self::map_post_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Self::attach_media_to_posts(&conn, &mut posts)?;
        Ok(posts)
    }

    /// 讀取供 P2P 同步給好友的資料（嚴格遵守不轉傳第三方貼文原則：僅同步本人發出的貼文與墓碑）。
    pub fn list_local_bundle_for_sync(
        &self,
        own_pubkey: &str,
        since_ts: Option<i64>,
        limit: usize,
    ) -> Result<LocalSyncBundle> {
        let conn = self.lock_conn()?;
        let min_ts = since_ts.unwrap_or(0);

        let mut pstmt = conn.prepare(
            "SELECT post_id, author_pubkey, author_name, content_text, links_json, created_at, signature, is_local, visibility, tags_json, updated_at
             FROM posts
             WHERE is_local = 1 AND author_pubkey = ?1 AND created_at >= ?2
             ORDER BY created_at DESC
             LIMIT ?3",
        )?;
        let mut posts = pstmt
            .query_map(params![own_pubkey, min_ts, limit as i64], Self::map_post_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Self::attach_media_to_posts(&conn, &mut posts)?;

        // 本人發出的所有留言與表情（包含對好友貼文的互動，因為是本人簽章的）
        let mut cstmt = conn.prepare(
            "SELECT comment_id, post_id, author_pubkey, author_name, content_text, links_json, media_json, created_at, updated_at, signature
             FROM comments
             WHERE author_pubkey = ?1 OR post_id IN (SELECT post_id FROM posts WHERE is_local = 1)
             ORDER BY created_at ASC",
        )?;
        let comments = cstmt
            .query_map(params![own_pubkey], Self::map_comment_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut rstmt = conn.prepare(
            "SELECT reaction_id, post_id, author_pubkey, emoji, active, updated_at, signature
             FROM reactions
             WHERE author_pubkey = ?1 OR post_id IN (SELECT post_id FROM posts WHERE is_local = 1)",
        )?;
        let reactions = rstmt
            .query_map(params![own_pubkey], |r| {
                Ok(Reaction {
                    reaction_id: r.get(0)?,
                    post_id: r.get(1)?,
                    author_pubkey: r.get(2)?,
                    emoji: r.get(3)?,
                    active: r.get::<_, i64>(4)? == 1,
                    updated_at: r.get(5)?,
                    signature: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut tstmt = conn.prepare(
            "SELECT post_id, author_pubkey, deleted_at, signature
             FROM tombstones WHERE author_pubkey = ?1 ORDER BY deleted_at DESC",
        )?;
        let tombstones = tstmt
            .query_map(params![own_pubkey], |r| {
                Ok(PostTombstone {
                    post_id: r.get(0)?,
                    author_pubkey: r.get(1)?,
                    deleted_at: r.get(2)?,
                    signature: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok((posts, comments, reactions, tombstones))
    }

    /// 讀取本機已簽章的刪除留言墓碑列表（供同步時一併通知好友抹除）。
    pub fn list_local_comment_tombstones(&self, own_pubkey: &str) -> Result<Vec<CommentTombstone>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT comment_id, post_id, author_pubkey, deleted_at, signature
             FROM comment_tombstones WHERE author_pubkey = ?1 ORDER BY deleted_at DESC",
        )?;
        let rows = stmt.query_map(params![own_pubkey], |r| {
            Ok(CommentTombstone {
                comment_id: r.get(0)?,
                post_id: r.get(1)?,
                author_pubkey: r.get(2)?,
                deleted_at: r.get(3)?,
                signature: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    fn map_comment_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Comment> {
        let links_str: String = r.get(5)?;
        let media_str: String = r.get(6)?;
        Ok(Comment {
            comment_id: r.get(0)?,
            post_id: r.get(1)?,
            author_pubkey: r.get(2)?,
            author_name: r.get(3)?,
            content_text: r.get(4)?,
            links: serde_json::from_str(&links_str).unwrap_or_default(),
            media: serde_json::from_str(&media_str).unwrap_or_default(),
            created_at: r.get(7)?,
            updated_at: r.get(8)?,
            signature: r.get(9)?,
        })
    }

    /// 讀取儲存於 SQLite 的留言，依 `post_id` 分組。
    pub fn list_persisted_comments_grouped(&self) -> Result<HashMap<String, Vec<Comment>>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT comment_id, post_id, author_pubkey, author_name, content_text, links_json, media_json, created_at, updated_at, signature
             FROM comments ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], Self::map_comment_row)?;
        let mut map: HashMap<String, Vec<Comment>> = HashMap::new();
        for row in rows {
            let c = row?;
            map.entry(c.post_id.clone()).or_default().push(c);
        }
        Ok(map)
    }

    /// 讀取儲存於 SQLite 的有效表情回饋，依 `post_id` 分組。
    pub fn list_persisted_reactions_grouped(&self) -> Result<HashMap<String, Vec<Reaction>>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT reaction_id, post_id, author_pubkey, emoji, active, updated_at, signature
             FROM reactions ORDER BY updated_at ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Reaction {
                reaction_id: r.get(0)?,
                post_id: r.get(1)?,
                author_pubkey: r.get(2)?,
                emoji: r.get(3)?,
                active: r.get::<_, i64>(4)? == 1,
                updated_at: r.get(5)?,
                signature: r.get(6)?,
            })
        })?;
        let mut map: HashMap<String, Vec<Reaction>> = HashMap::new();
        for row in rows {
            let r = row?;
            map.entry(r.post_id.clone()).or_default().push(r);
        }
        Ok(map)
    }

    /// 依 `media_id` 尋找已存在於本機磁碟的媒體檔案與 MIME 類型（涵蓋貼文、留言、私訊與頭像封面媒體）。
    pub fn find_media_file(&self, media_id: &str) -> Result<Option<(MediaAsset, PathBuf)>> {
        let conn = self.lock_conn()?;
        let map_row = |r: &rusqlite::Row<'_>| {
            Ok(MediaAsset {
                media_id: r.get(0)?,
                post_id: r.get(1)?,
                media_type: r.get(2)?,
                mime_type: r.get(3)?,
                file_name: r.get(4)?,
                local_path: r.get(5)?,
                file_hash: r.get(6)?,
                size_bytes: r.get::<_, i64>(7)? as u64,
            })
        };
        let asset = conn
            .query_row(
                "SELECT media_id, post_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes
                 FROM media_assets WHERE media_id = ?1",
                params![media_id],
                map_row,
            )
            .optional()?
            .or(conn
                .query_row(
                    "SELECT media_id, post_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes
                     FROM comment_media_assets WHERE media_id = ?1",
                    params![media_id],
                    map_row,
                )
                .optional()?)
            .or(conn
                .query_row(
                    "SELECT media_id, msg_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes
                     FROM dm_media_assets WHERE media_id = ?1",
                    params![media_id],
                    map_row,
                )
                .optional()?)
            .or(conn
                .query_row(
                    "SELECT media_id, owner_pubkey, 'image', mime_type, file_name, local_path, file_hash, size_bytes
                     FROM profile_media_assets WHERE media_id = ?1",
                    params![media_id],
                    map_row,
                )
                .optional()?);

        if let Some(a) = asset
            && !a.local_path.is_empty() {
                let full = self.data_dir.join(&a.local_path);
                if full.exists() {
                    return Ok(Some((a, full)));
                }
            }
        Ok(None)
    }

    /// 僅查詢本機發佈之媒體（供遠端讀取時驗證該媒體確屬本機 `is_local = 1`，涵蓋貼文、留言、私訊與頭像封面）。
    pub fn find_local_own_media_file(&self, media_id: &str) -> Result<Option<(MediaAsset, PathBuf)>> {
        let conn = self.lock_conn()?;
        let map_row = |r: &rusqlite::Row<'_>| {
            Ok(MediaAsset {
                media_id: r.get(0)?,
                post_id: r.get(1)?,
                media_type: r.get(2)?,
                mime_type: r.get(3)?,
                file_name: r.get(4)?,
                local_path: r.get(5)?,
                file_hash: r.get(6)?,
                size_bytes: r.get::<_, i64>(7)? as u64,
            })
        };
        let asset = conn
            .query_row(
                "SELECT media_id, post_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes
                 FROM media_assets WHERE media_id = ?1 AND is_local = 1",
                params![media_id],
                map_row,
            )
            .optional()?
            .or(conn
                .query_row(
                    "SELECT media_id, post_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes
                     FROM comment_media_assets WHERE media_id = ?1 AND is_local = 1",
                    params![media_id],
                    map_row,
                )
                .optional()?)
            .or(conn
                .query_row(
                    "SELECT media_id, msg_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes
                     FROM dm_media_assets WHERE media_id = ?1 AND is_local = 1",
                    params![media_id],
                    map_row,
                )
                .optional()?)
            .or(conn
                .query_row(
                    "SELECT media_id, owner_pubkey, 'image', mime_type, file_name, local_path, file_hash, size_bytes
                     FROM profile_media_assets WHERE media_id = ?1 AND is_local = 1",
                    params![media_id],
                    map_row,
                )
                .optional()?);

        if let Some(a) = asset {
            let full = self.data_dir.join(&a.local_path);
            if full.exists() {
                return Ok(Some((a, full)));
            }
        }
        Ok(None)
    }

    /// 儲存一對一私訊附加的圖片或影片至 `data/media/`。
    pub fn save_dm_media(
        &self,
        msg_id: &str,
        file_name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<MediaAsset> {
        let asset = self.store_media_blob(msg_id, file_name, mime_type, bytes)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO dm_media_assets
                (media_id, msg_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes, is_local)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1)",
            params![
                asset.media_id,
                msg_id,
                asset.media_type,
                asset.mime_type,
                asset.file_name,
                asset.local_path,
                asset.file_hash,
                asset.size_bytes as i64,
            ],
        )?;
        Ok(asset)
    }

    /// 簽署並儲存本地發出的一對一加密私訊。
    pub fn create_local_dm(
        &self,
        signing_key: &SigningKey,
        recipient_pubkey: &str,
        content_text: &str,
        links: Vec<LinkItem>,
        mut media: Vec<MediaAsset>,
    ) -> Result<DirectMessage> {
        let clean_recipient = recipient_pubkey.trim().to_ascii_lowercase();
        let sender_pubkey = pubkey_hex(signing_key);
        let msg_id = Uuid::new_v4().to_string();
        for m in &mut media {
            m.post_id = msg_id.clone();
        }
        let merged_links = merge_links_with_extracted(links, content_text);
        let created_at = Utc::now().timestamp();

        let mut dm = DirectMessage {
            msg_id: msg_id.clone(),
            sender_pubkey,
            recipient_pubkey: clean_recipient.clone(),
            content_text: content_text.to_string(),
            links: merged_links,
            media,
            created_at,
            read_at: None,
            signature: String::new(),
        };
        dm.signature = sign_direct_message(signing_key, &dm);

        let links_json = serde_json::to_string(&dm.links)?;
        let media_json = serde_json::to_string(&dm.media)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO direct_messages
                (msg_id, peer_pubkey, sender_pubkey, recipient_pubkey, content_text, links_json, media_json, created_at, read_at, signature)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9)",
            params![
                dm.msg_id,
                clean_recipient,
                dm.sender_pubkey,
                dm.recipient_pubkey,
                dm.content_text,
                links_json,
                media_json,
                dm.created_at,
                dm.signature,
            ],
        )?;
        for m in &dm.media {
            conn.execute(
                "UPDATE dm_media_assets SET msg_id = ?1 WHERE media_id = ?2",
                params![dm.msg_id, m.media_id],
            )?;
        }
        Ok(dm)
    }

    /// 寫入經過 Ed25519 驗簽的跨裝置／好友一對一私訊，回傳是否為全新收到之訊息。
    pub fn upsert_incoming_dm(&self, own_pubkey: &str, dm: &DirectMessage) -> Result<bool> {
        if !verify_direct_message(dm) {
            return Err(HereonError::Crypto("私訊數位簽章無效".to_string()));
        }
        let peer_pubkey = if dm.sender_pubkey == own_pubkey {
            dm.recipient_pubkey.trim().to_ascii_lowercase()
        } else {
            dm.sender_pubkey.trim().to_ascii_lowercase()
        };
        let links_json = serde_json::to_string(&dm.links)?;
        let media_json = serde_json::to_string(&dm.media)?;
        let conn = self.lock_conn()?;
        let tombstoned: i64 = conn.query_row(
            "SELECT COUNT(*) FROM dm_tombstones WHERE msg_id = ?1",
            params![dm.msg_id],
            |r| r.get(0),
        )?;
        if tombstoned > 0 {
            return Ok(false);
        }
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM direct_messages WHERE msg_id = ?1",
            params![dm.msg_id],
            |r| r.get(0),
        )?;
        if exists > 0 {
            if let Some(read_ts) = dm.read_at {
                conn.execute(
                    "UPDATE direct_messages SET read_at = COALESCE(read_at, ?1) WHERE msg_id = ?2",
                    params![read_ts, dm.msg_id],
                )?;
            }
            return Ok(false);
        }
        conn.execute(
            "INSERT INTO direct_messages
                (msg_id, peer_pubkey, sender_pubkey, recipient_pubkey, content_text, links_json, media_json, created_at, read_at, signature)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                dm.msg_id,
                peer_pubkey,
                dm.sender_pubkey,
                dm.recipient_pubkey,
                dm.content_text,
                links_json,
                media_json,
                dm.created_at,
                dm.read_at,
                dm.signature,
            ],
        )?;
        Ok(true)
    }

    /// 讀取與指定好友的一對一私訊對話紀錄（由舊到新排序）。
    pub fn list_dm_messages(&self, peer_pubkey: &str, limit: usize) -> Result<Vec<DirectMessage>> {
        let clean_peer = peer_pubkey.trim().to_ascii_lowercase();
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT msg_id, sender_pubkey, recipient_pubkey, content_text, links_json, media_json, created_at, read_at, signature
             FROM direct_messages
             WHERE peer_pubkey = ?1
             ORDER BY created_at DESC
             LIMIT ?2",
        )?;
        let mut rows: Vec<DirectMessage> = stmt
            .query_map(params![clean_peer, limit as i64], |r| {
                let links_raw: String = r.get(4)?;
                let media_raw: String = r.get(5)?;
                Ok(DirectMessage {
                    msg_id: r.get(0)?,
                    sender_pubkey: r.get(1)?,
                    recipient_pubkey: r.get(2)?,
                    content_text: r.get(3)?,
                    links: serde_json::from_str(&links_raw).unwrap_or_default(),
                    media: serde_json::from_str(&media_raw).unwrap_or_default(),
                    created_at: r.get(6)?,
                    read_at: r.get(7)?,
                    signature: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.reverse();
        Ok(rows)
    }

    /// 取得傳送給指定好友之近期私訊供 P2P 連線同步補發。
    pub fn list_dm_messages_for_sync(
        &self,
        own_pubkey: &str,
        peer_pubkey: &str,
        limit: usize,
    ) -> Result<Vec<DirectMessage>> {
        let clean_peer = peer_pubkey.trim().to_ascii_lowercase();
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT msg_id, sender_pubkey, recipient_pubkey, content_text, links_json, media_json, created_at, read_at, signature
             FROM direct_messages
             WHERE peer_pubkey = ?1 AND sender_pubkey = ?2
             ORDER BY created_at DESC
             LIMIT ?3",
        )?;
        let rows: Vec<DirectMessage> = stmt
            .query_map(params![clean_peer, own_pubkey, limit as i64], |r| {
                let links_raw: String = r.get(4)?;
                let media_raw: String = r.get(5)?;
                Ok(DirectMessage {
                    msg_id: r.get(0)?,
                    sender_pubkey: r.get(1)?,
                    recipient_pubkey: r.get(2)?,
                    content_text: r.get(3)?,
                    links: serde_json::from_str(&links_raw).unwrap_or_default(),
                    media: serde_json::from_str(&media_raw).unwrap_or_default(),
                    created_at: r.get(6)?,
                    read_at: r.get(7)?,
                    signature: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 將好友傳來的未讀私訊全部標記為已讀，並回傳已讀取之最新訊息時間戳記。
    pub fn mark_dm_conversation_read(&self, peer_pubkey: &str, own_pubkey: &str) -> Result<i64> {
        let clean_peer = peer_pubkey.trim().to_ascii_lowercase();
        let now = Utc::now().timestamp();
        let conn = self.lock_conn()?;
        let max_ts: Option<i64> = conn
            .query_row(
                "SELECT MAX(created_at) FROM direct_messages
                 WHERE peer_pubkey = ?1 AND sender_pubkey != ?2 AND read_at IS NULL",
                params![clean_peer, own_pubkey],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        conn.execute(
            "UPDATE direct_messages SET read_at = ?1
             WHERE peer_pubkey = ?2 AND sender_pubkey != ?3 AND read_at IS NULL",
            params![now, clean_peer, own_pubkey],
        )?;
        Ok(max_ts.unwrap_or(0))
    }

    /// 當對方傳回私訊已讀回執時，標記本機發出的訊息為已讀。
    pub fn mark_dm_read_by_remote(
        &self,
        peer_pubkey: &str,
        own_pubkey: &str,
        up_to_ts: i64,
    ) -> Result<()> {
        if up_to_ts <= 0 {
            return Ok(());
        }
        let clean_peer = peer_pubkey.trim().to_ascii_lowercase();
        let now = Utc::now().timestamp();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE direct_messages SET read_at = COALESCE(read_at, ?1)
             WHERE peer_pubkey = ?2 AND sender_pubkey = ?3 AND created_at <= ?4 AND read_at IS NULL",
            params![now, clean_peer, own_pubkey, up_to_ts],
        )?;
        Ok(())
    }

    /// 彙整所有好友私訊對話摘要（最後一則訊息與未讀數）。
    pub fn list_dm_conversation_stats(
        &self,
        own_pubkey: &str,
    ) -> Result<HashMap<String, (Option<DirectMessage>, usize)>> {
        let conn = self.lock_conn()?;
        let mut unread_map: HashMap<String, usize> = HashMap::new();
        {
            let mut ustmt = conn.prepare(
                "SELECT peer_pubkey, COUNT(*) FROM direct_messages
                 WHERE sender_pubkey != ?1 AND read_at IS NULL
                 GROUP BY peer_pubkey",
            )?;
            let urows = ustmt.query_map(params![own_pubkey], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize))
            })?;
            for row in urows {
                let (pk, cnt) = row?;
                unread_map.insert(pk, cnt);
            }
        }

        let mut stmt = conn.prepare(
            "SELECT peer_pubkey, msg_id, sender_pubkey, recipient_pubkey, content_text, links_json, media_json, created_at, read_at, signature
             FROM direct_messages
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let peer_pk: String = r.get(0)?;
            let links_raw: String = r.get(5)?;
            let media_raw: String = r.get(6)?;
            Ok((
                peer_pk,
                DirectMessage {
                    msg_id: r.get(1)?,
                    sender_pubkey: r.get(2)?,
                    recipient_pubkey: r.get(3)?,
                    content_text: r.get(4)?,
                    links: serde_json::from_str(&links_raw).unwrap_or_default(),
                    media: serde_json::from_str(&media_raw).unwrap_or_default(),
                    created_at: r.get(7)?,
                    read_at: r.get(8)?,
                    signature: r.get(9)?,
                },
            ))
        })?;

        let mut out: HashMap<String, (Option<DirectMessage>, usize)> = HashMap::new();
        for row in rows {
            let (pk, dm) = row?;
            out.entry(pk.clone()).or_insert_with(|| {
                let cnt = unread_map.remove(&pk).unwrap_or(0);
                (Some(dm), cnt)
            });
        }
        for (pk, cnt) in unread_map {
            out.entry(pk).or_insert((None, cnt));
        }
        Ok(out)
    }

    /// 尋找某個私訊媒體 ID 的對方節點公鑰，供按需即時拉取相片／影片。
    pub fn find_dm_media_owner(&self, media_id: &str) -> Result<Option<String>> {
        let conn = self.lock_conn()?;
        let pattern = format!("%\"{media_id}\"%");
        let row: Option<String> = conn
            .query_row(
                "SELECT sender_pubkey FROM direct_messages WHERE media_json LIKE ?1 LIMIT 1",
                params![pattern],
                |r| r.get(0),
            )
            .optional()?;
        Ok(row)
    }

    /// 刪除單則私訊；若為本人發送的訊息，額外建立簽章墓碑以便同步收回對方對話內的該則私訊。
    pub fn delete_dm_message(
        &self,
        signing_key: &SigningKey,
        msg_id: &str,
    ) -> Result<(String, Option<DmTombstone>)> {
        let my_pubkey = pubkey_hex(signing_key);
        let media_paths: Vec<String>;
        let peer_pubkey: String;
        let tombstone_opt: Option<DmTombstone>;
        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            let row: Option<(String, String, String)> = tx
                .query_row(
                    "SELECT peer_pubkey, sender_pubkey, recipient_pubkey
                     FROM direct_messages
                     WHERE msg_id = ?1",
                    params![msg_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let Some((peer_pk, sender_pk, recipient_pk)) = row else {
                return Err(HereonError::NotFound("找不到欲刪除的私訊".to_string()));
            };
            peer_pubkey = peer_pk;
            {
                let mut stmt = tx.prepare(
                    "SELECT local_path FROM dm_media_assets WHERE msg_id = ?1 AND local_path != ''",
                )?;
                media_paths = stmt
                    .query_map(params![msg_id], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
            }
            let deleted_at = Utc::now().timestamp();
            if sender_pk == my_pubkey {
                let mut t = DmTombstone {
                    msg_id: msg_id.to_string(),
                    sender_pubkey: sender_pk.clone(),
                    recipient_pubkey: recipient_pk.clone(),
                    deleted_at,
                    signature: String::new(),
                };
                t.signature = sign_dm_tombstone(signing_key, &t);
                tx.execute(
                    "INSERT OR REPLACE INTO dm_tombstones
                        (msg_id, peer_pubkey, sender_pubkey, recipient_pubkey, deleted_at, signature, local_only)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
                    params![
                        t.msg_id,
                        peer_pubkey,
                        t.sender_pubkey,
                        t.recipient_pubkey,
                        t.deleted_at,
                        t.signature,
                    ],
                )?;
                tombstone_opt = Some(t);
            } else {
                tx.execute(
                    "INSERT OR REPLACE INTO dm_tombstones
                        (msg_id, peer_pubkey, sender_pubkey, recipient_pubkey, deleted_at, signature, local_only)
                     VALUES (?1, ?2, ?3, ?4, ?5, '', 1)",
                    params![msg_id, peer_pubkey, sender_pk, recipient_pk, deleted_at],
                )?;
                tombstone_opt = None;
            }
            tx.execute(
                "DELETE FROM dm_media_assets WHERE msg_id = ?1",
                params![msg_id],
            )?;
            tx.execute(
                "DELETE FROM direct_messages WHERE msg_id = ?1",
                params![msg_id],
            )?;
            tx.commit()?;
        }
        for rel in media_paths {
            let _ = std::fs::remove_file(self.data_dir.join(rel));
        }
        Ok((peer_pubkey, tombstone_opt))
    }

    /// 清空本機與指定好友的一對一私訊對話（僅清除本機紀錄與附件，並寫入本機墓碑防止重連同步復活）。
    pub fn clear_dm_conversation(&self, peer_pubkey: &str) -> Result<usize> {
        let clean_peer = peer_pubkey.trim().to_ascii_lowercase();
        let media_paths: Vec<String>;
        let deleted_count: usize;
        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            let msgs: Vec<(String, String, String)> = {
                let mut stmt = tx.prepare(
                    "SELECT msg_id, sender_pubkey, recipient_pubkey
                     FROM direct_messages
                     WHERE peer_pubkey = ?1",
                )?;
                
                stmt
                    .query_map(params![clean_peer], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            {
                let mut stmt = tx.prepare(
                    "SELECT local_path FROM dm_media_assets
                     WHERE local_path != ''
                       AND msg_id IN (SELECT msg_id FROM direct_messages WHERE peer_pubkey = ?1)",
                )?;
                media_paths = stmt
                    .query_map(params![clean_peer], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
            }
            let now = Utc::now().timestamp();
            for (msg_id, sender_pk, recipient_pk) in &msgs {
                tx.execute(
                    "INSERT OR IGNORE INTO dm_tombstones
                        (msg_id, peer_pubkey, sender_pubkey, recipient_pubkey, deleted_at, signature, local_only)
                     VALUES (?1, ?2, ?3, ?4, ?5, '', 1)",
                    params![msg_id, clean_peer, sender_pk, recipient_pk, now],
                )?;
            }
            tx.execute(
                "DELETE FROM dm_media_assets
                 WHERE msg_id IN (SELECT msg_id FROM direct_messages WHERE peer_pubkey = ?1)",
                params![clean_peer],
            )?;
            deleted_count = tx.execute(
                "DELETE FROM direct_messages WHERE peer_pubkey = ?1",
                params![clean_peer],
            )?;
            tx.commit()?;
        }
        for rel in media_paths {
            let _ = std::fs::remove_file(self.data_dir.join(rel));
        }
        Ok(deleted_count)
    }

    /// 套用遠端發送方傳來的簽章刪除私訊墓碑，若本機存有該則私訊則一併清除並回傳 `true`。
    pub fn apply_remote_dm_tombstone(
        &self,
        own_pubkey: &str,
        tombstone: &DmTombstone,
    ) -> Result<bool> {
        if !verify_dm_tombstone(tombstone) {
            return Err(HereonError::Crypto("刪除私訊墓碑簽章驗證失敗".to_string()));
        }
        if tombstone.recipient_pubkey != own_pubkey {
            return Ok(false);
        }
        let clean_peer = tombstone.sender_pubkey.trim().to_ascii_lowercase();
        let media_paths: Vec<String>;
        let deleted: bool;
        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT OR IGNORE INTO dm_tombstones
                    (msg_id, peer_pubkey, sender_pubkey, recipient_pubkey, deleted_at, signature, local_only)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
                params![
                    tombstone.msg_id,
                    clean_peer,
                    tombstone.sender_pubkey,
                    tombstone.recipient_pubkey,
                    tombstone.deleted_at,
                    tombstone.signature,
                ],
            )?;
            let existing_sender: Option<String> = tx
                .query_row(
                    "SELECT sender_pubkey FROM direct_messages WHERE msg_id = ?1",
                    params![tombstone.msg_id],
                    |r| r.get(0),
                )
                .optional()?;
            if existing_sender.as_deref() == Some(tombstone.sender_pubkey.as_str()) {
                {
                    let mut stmt = tx.prepare(
                        "SELECT local_path FROM dm_media_assets WHERE msg_id = ?1 AND local_path != ''",
                    )?;
                    media_paths = stmt
                        .query_map(params![tombstone.msg_id], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                }
                tx.execute(
                    "DELETE FROM dm_media_assets WHERE msg_id = ?1",
                    params![tombstone.msg_id],
                )?;
                tx.execute(
                    "DELETE FROM direct_messages WHERE msg_id = ?1",
                    params![tombstone.msg_id],
                )?;
                deleted = true;
            } else {
                media_paths = Vec::new();
                deleted = false;
            }
            tx.commit()?;
        }
        for rel in media_paths {
            let _ = std::fs::remove_file(self.data_dir.join(rel));
        }
        Ok(deleted)
    }

    /// 取得傳送給指定好友之本人發起私訊刪除墓碑，供 P2P 連線同步套用收回。
    pub fn list_dm_tombstones_for_sync(
        &self,
        own_pubkey: &str,
        peer_pubkey: &str,
        limit: usize,
    ) -> Result<Vec<DmTombstone>> {
        let clean_peer = peer_pubkey.trim().to_ascii_lowercase();
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT msg_id, sender_pubkey, recipient_pubkey, deleted_at, signature
             FROM dm_tombstones
             WHERE peer_pubkey = ?1 AND sender_pubkey = ?2 AND local_only = 0 AND signature != ''
             ORDER BY deleted_at DESC
             LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![clean_peer, own_pubkey, limit as i64], |r| {
                Ok(DmTombstone {
                    msg_id: r.get(0)?,
                    sender_pubkey: r.get(1)?,
                    recipient_pubkey: r.get(2)?,
                    deleted_at: r.get(3)?,
                    signature: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 記錄本人貼文已被某位好友讀取／同步觸及（嚴格排除本人重複計入）。
    pub fn record_post_reach(&self, post_id: &str, viewer_pubkey: &str) -> Result<()> {
        let clean_viewer = viewer_pubkey.trim().to_ascii_lowercase();
        if post_id.is_empty() || clean_viewer.is_empty() {
            return Ok(());
        }
        let conn = self.lock_conn()?;
        let own_local: Option<(String, i64)> = conn
            .query_row(
                "SELECT author_pubkey, is_local FROM posts WHERE post_id = ?1",
                params![post_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((author_pk, is_local)) = own_local else {
            return Ok(());
        };
        if is_local != 1 || author_pk == clean_viewer {
            return Ok(());
        }
        let now = Utc::now().timestamp();
        conn.execute(
            "INSERT INTO post_reach (post_id, viewer_pubkey, first_seen_at, last_seen_at)
             VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(post_id, viewer_pubkey) DO UPDATE SET last_seen_at = excluded.last_seen_at",
            params![post_id, clean_viewer, now],
        )?;
        Ok(())
    }

    /// 計算本人所有貼文的觸及不重複人數（彙整閱讀回執、同步觸及與貼文互動好友）。
    pub fn list_own_post_reach_counts(&self, own_pubkey: &str) -> Result<HashMap<String, usize>> {
        let conn = self.lock_conn()?;
        let mut viewers_by_post: HashMap<String, std::collections::HashSet<String>> =
            HashMap::new();

        {
            let mut stmt = conn.prepare(
                "SELECT r.post_id, r.viewer_pubkey
                 FROM post_reach r
                 JOIN posts p ON p.post_id = r.post_id
                 WHERE p.is_local = 1 AND p.author_pubkey = ?1 AND r.viewer_pubkey != ?1",
            )?;
            let rows = stmt.query_map(params![own_pubkey], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (pid, vpk) = row?;
                viewers_by_post.entry(pid).or_default().insert(vpk);
            }
        }
        {
            let mut stmt = conn.prepare(
                "SELECT c.post_id, c.author_pubkey
                 FROM comments c
                 JOIN posts p ON p.post_id = c.post_id
                 WHERE p.is_local = 1 AND p.author_pubkey = ?1 AND c.author_pubkey != ?1",
            )?;
            let rows = stmt.query_map(params![own_pubkey], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (pid, vpk) = row?;
                viewers_by_post.entry(pid).or_default().insert(vpk);
            }
        }
        {
            let mut stmt = conn.prepare(
                "SELECT r.post_id, r.author_pubkey
                 FROM reactions r
                 JOIN posts p ON p.post_id = r.post_id
                 WHERE p.is_local = 1 AND p.author_pubkey = ?1 AND r.author_pubkey != ?1 AND r.active = 1",
            )?;
            let rows = stmt.query_map(params![own_pubkey], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (pid, vpk) = row?;
                viewers_by_post.entry(pid).or_default().insert(vpk);
            }
        }

        Ok(viewers_by_post
            .into_iter()
            .map(|(pid, set)| (pid, set.len()))
            .collect())
    }

    /// 繁體中文 FTS5 全文檢索：3 字以上自動使用 `trigram` 索引，1–2 字自動降級為安全的 `LIKE` 查詢。
    pub fn search_persisted_posts(
        &self,
        query: &str,
        include_cached: bool,
        limit: usize,
    ) -> Result<Vec<Post>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }

        let conn = self.lock_conn()?;
        let char_count = q.chars().count();
        let mut posts = if char_count >= 3 {
            let escaped = q.replace('"', "\"\"");
            let match_expr = format!("\"{escaped}\"");
            let sql = if include_cached {
                "SELECT p.post_id, p.author_pubkey, p.author_name, p.content_text, p.links_json, p.created_at, p.signature, p.is_local, p.visibility, p.tags_json, p.updated_at
                 FROM posts_fts fts
                 JOIN posts p ON p.post_id = fts.post_id
                 LEFT JOIN peers f ON p.author_pubkey = f.peer_pubkey
                 WHERE posts_fts MATCH ?1 AND (p.is_local = 1 OR (f.relationship = 'accepted' AND f.is_allowed = 1))
                 ORDER BY p.created_at DESC
                 LIMIT ?2"
            } else {
                "SELECT p.post_id, p.author_pubkey, p.author_name, p.content_text, p.links_json, p.created_at, p.signature, p.is_local, p.visibility, p.tags_json, p.updated_at
                 FROM posts_fts fts
                 JOIN posts p ON p.post_id = fts.post_id
                 WHERE posts_fts MATCH ?1 AND p.is_local = 1
                 ORDER BY p.created_at DESC
                 LIMIT ?2"
            };
            let mut stmt = conn.prepare(sql)?;
            stmt.query_map(params![match_expr, limit as i64], Self::map_post_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            let like_pattern = format!("%{q}%");
            let sql = if include_cached {
                "SELECT p.post_id, p.author_pubkey, p.author_name, p.content_text, p.links_json, p.created_at, p.signature, p.is_local, p.visibility, p.tags_json, p.updated_at
                 FROM posts p
                 LEFT JOIN peers f ON p.author_pubkey = f.peer_pubkey
                 WHERE (p.content_text LIKE ?1 OR p.links_json LIKE ?1)
                   AND (p.is_local = 1 OR (f.relationship = 'accepted' AND f.is_allowed = 1))
                 ORDER BY p.created_at DESC
                 LIMIT ?2"
            } else {
                "SELECT p.post_id, p.author_pubkey, p.author_name, p.content_text, p.links_json, p.created_at, p.signature, p.is_local, p.visibility, p.tags_json, p.updated_at
                 FROM posts p
                 WHERE (p.content_text LIKE ?1 OR p.links_json LIKE ?1)
                   AND p.is_local = 1
                 ORDER BY p.created_at DESC
                 LIMIT ?2"
            };
            let mut stmt = conn.prepare(sql)?;
            stmt.query_map(params![like_pattern, limit as i64], Self::map_post_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };

        Self::attach_media_to_posts(&conn, &mut posts)?;
        Ok(posts)
    }

    /// 列出所有透明本機篩選規則。
    pub fn list_filter_rules(&self) -> Result<Vec<FilterRule>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT rule_id, rule_type, pattern, enabled, created_at
             FROM filter_rules ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(FilterRule {
                rule_id: r.get(0)?,
                rule_type: r.get(1)?,
                pattern: r.get(2)?,
                enabled: r.get::<_, i64>(3)? == 1,
                created_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 新增本機篩選規則（`mute_keyword` / `pin_keyword` / `media_only`）。
    pub fn add_filter_rule(&self, rule_type: &str, pattern: &str) -> Result<FilterRule> {
        if !matches!(rule_type, "mute_keyword" | "pin_keyword" | "media_only") {
            return Err(HereonError::InvalidInput("不支援的篩選規則類型".to_string()));
        }
        let clean_pat = pattern.trim().to_string();
        if rule_type != "media_only" && clean_pat.is_empty() {
            return Err(HereonError::InvalidInput("關鍵字規則不可為空".to_string()));
        }
        let rule = FilterRule {
            rule_id: Uuid::new_v4().to_string(),
            rule_type: rule_type.to_string(),
            pattern: clean_pat,
            enabled: true,
            created_at: Utc::now().timestamp(),
        };
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO filter_rules (rule_id, rule_type, pattern, enabled, created_at)
             VALUES (?1, ?2, ?3, 1, ?4)",
            params![rule.rule_id, rule.rule_type, rule.pattern, rule.created_at],
        )?;
        Ok(rule)
    }

    /// 切換本機篩選規則啟用／停用狀態。
    pub fn toggle_filter_rule(&self, rule_id: &str) -> Result<FilterRule> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE filter_rules SET enabled = CASE WHEN enabled = 1 THEN 0 ELSE 1 END WHERE rule_id = ?1",
            params![rule_id],
        )?;
        conn.query_row(
            "SELECT rule_id, rule_type, pattern, enabled, created_at FROM filter_rules WHERE rule_id = ?1",
            params![rule_id],
            |r| {
                Ok(FilterRule {
                    rule_id: r.get(0)?,
                    rule_type: r.get(1)?,
                    pattern: r.get(2)?,
                    enabled: r.get::<_, i64>(3)? == 1,
                    created_at: r.get(4)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| HereonError::NotFound("找不到篩選規則".to_string()))
    }

    /// 刪除本機篩選規則。
    pub fn delete_filter_rule(&self, rule_id: &str) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM filter_rules WHERE rule_id = ?1",
            params![rule_id],
        )?;
        Ok(())
    }

    /// 一鍵匯出單檔加密個人資產備份（`.hereon-backup`：內含一致性 SQLite 熱備份與本機媒體資料夾）。
    pub fn export_encrypted_backup(&self, password: &str) -> Result<Vec<u8>> {
        if password.is_empty() {
            return Err(HereonError::InvalidInput("匯出備份密碼不可為空".to_string()));
        }

        let temp_dir = std::env::temp_dir().join(format!("hereon-exp-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir)?;
        let snapshot_path = temp_dir.join("hereon.db");

        {
            let conn = self.lock_conn()?;
            let escaped = snapshot_path.to_string_lossy().replace('\'', "''");
            conn.execute_batch(&format!("VACUUM INTO '{escaped}';"))?;
        }

        let mut zip_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut zip_buf);
            let options = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);

            zip.start_file("hereon.db", options)
                .map_err(|e| HereonError::Backup(format!("寫入備份資料庫失敗：{e}")))?;
            let db_bytes = std::fs::read(&snapshot_path)?;
            zip.write_all(&db_bytes)?;

            if self.media_dir.exists() {
                for entry in std::fs::read_dir(&self.media_dir)? {
                    let entry = entry?;
                    let path = entry.path();
                    if path.is_file()
                        && let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                            zip.start_file(format!("media/{name}"), options)
                                .map_err(|e| HereonError::Backup(format!("寫入備份媒體失敗：{e}")))?;
                            let bytes = std::fs::read(&path)?;
                            zip.write_all(&bytes)?;
                        }
                }
            }
            zip.finish()
                .map_err(|e| HereonError::Backup(format!("封裝 Zip 失敗：{e}")))?;
        }

        let _ = std::fs::remove_dir_all(&temp_dir);
        encrypt_bytes_with_password(&zip_buf.into_inner(), password)
    }

    /// 驗證並還原加密備份檔（`.hereon-backup`）至指定資料目錄（含 Zip Slip 路徑安全檢查）。
    pub fn restore_encrypted_backup(
        backup_bytes: &[u8],
        password: &str,
        target_data_dir: &Path,
    ) -> Result<()> {
        let zip_bytes = decrypt_bytes_with_password(backup_bytes, password)?;
        let reader = std::io::Cursor::new(zip_bytes);
        let mut archive = ZipArchive::new(reader)
            .map_err(|e| HereonError::Backup(format!("解析備份壓縮檔失敗：{e}")))?;

        let stage_dir = std::env::temp_dir().join(format!("hereon-rst-{}", Uuid::new_v4()));
        std::fs::create_dir_all(stage_dir.join("media"))?;

        let mut has_db = false;
        for i in 0..archive.len() {
            let mut file = archive
                .by_index(i)
                .map_err(|e| HereonError::Backup(format!("讀取備份項目失敗：{e}")))?;
            let Some(rel_path) = file.enclosed_name().map(|p| p.to_path_buf()) else {
                let _ = std::fs::remove_dir_all(&stage_dir);
                return Err(HereonError::Backup("備份檔包含不安全路徑".to_string()));
            };
            if file.is_dir() {
                continue;
            }
            let norm = rel_path.to_string_lossy().replace('\\', "/");
            if norm == "hereon.db" {
                has_db = true;
            } else if !norm.starts_with("media/") {
                continue;
            }

            let out_path = stage_dir.join(&rel_path);
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut buf = Vec::new();
            file.read_to_end(&mut buf)?;
            std::fs::write(&out_path, &buf)?;
        }

        if !has_db {
            let _ = std::fs::remove_dir_all(&stage_dir);
            return Err(HereonError::Backup("備份檔內缺少 hereon.db".to_string()));
        }

        // 確認資料庫可開啟且身分紀錄完整
        {
            let test_conn = Connection::open(stage_dir.join("hereon.db"))?;
            let count: i64 = test_conn.query_row(
                "SELECT COUNT(*) FROM local_identity WHERE id = 1",
                [],
                |r| r.get(0),
            )?;
            if count == 0 {
                let _ = std::fs::remove_dir_all(&stage_dir);
                return Err(HereonError::Backup("備份資料庫內無有效身分資料".to_string()));
            }
        }

        std::fs::create_dir_all(target_data_dir)?;
        std::fs::create_dir_all(target_data_dir.join("media"))?;
        std::fs::create_dir_all(target_data_dir.join("peer_cache"))?;

        // 清除舊 WAL / SHM 檔案再替換主資料庫
        for suffix in ["hereon.db", "hereon.db-wal", "hereon.db-shm"] {
            let p = target_data_dir.join(suffix);
            if p.exists() {
                let _ = std::fs::remove_file(p);
            }
        }
        std::fs::copy(stage_dir.join("hereon.db"), target_data_dir.join("hereon.db"))?;

        for entry in std::fs::read_dir(stage_dir.join("media"))? {
            let entry = entry?;
            if entry.path().is_file()
                && let Some(name) = entry.path().file_name() {
                    std::fs::copy(entry.path(), target_data_dir.join("media").join(name))?;
                }
        }

        let _ = std::fs::remove_dir_all(&stage_dir);
        Ok(())
    }

    /// 列出所有本機興趣關鍵字（手動設定＋瀏覽習慣學到，依權重高到低）。
    pub fn list_user_interests(&self) -> Result<Vec<UserInterest>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT keyword, weight, source, updated_at
             FROM user_interests ORDER BY weight DESC, updated_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(UserInterest {
                keyword: r.get(0)?,
                weight: r.get(1)?,
                source: r.get(2)?,
                updated_at: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 新增或更新一個興趣關鍵字（`source` 可為 `"manual"` 或 `"learned"`）。
    pub fn upsert_user_interest(&self, keyword: &str, weight: f64, source: &str) -> Result<UserInterest> {
        let clean = keyword.trim().to_lowercase();
        if clean.is_empty() {
            return Err(HereonError::InvalidInput("興趣關鍵字不可為空".to_string()));
        }
        let now = Utc::now().timestamp();
        let clamped = weight.clamp(-5.0, 10.0);
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO user_interests (keyword, weight, source, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(keyword) DO UPDATE SET
                weight = excluded.weight,
                source = CASE WHEN user_interests.source = 'manual' AND excluded.source = 'learned' THEN 'manual' ELSE excluded.source END,
                updated_at = excluded.updated_at",
            params![clean, clamped, source, now],
        )?;
        Ok(UserInterest {
            keyword: clean,
            weight: clamped,
            source: source.to_string(),
            updated_at: now,
        })
    }

    /// 刪除指定興趣關鍵字。
    pub fn delete_user_interest(&self, keyword: &str) -> Result<()> {
        let clean = keyword.trim().to_lowercase();
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM user_interests WHERE keyword = ?1",
            params![clean],
        )?;
        Ok(())
    }

    /// 記錄一次純本機互動訊號，並在 `learning_enabled == true` 時動態更新學習詞庫權重。
    pub fn record_interaction_event(&self, signal: &InteractionSignal) -> Result<()> {
        let settings = self.get_settings()?;
        let now = Utc::now().timestamp();
        let event_id = Uuid::new_v4().to_string();
        let kw_json = serde_json::to_string(&signal.keywords)?;

        let delta = match signal.event_type.as_str() {
            "not_interested" => -1.8,
            "video_play" => 1.4,
            "comment" => 1.3,
            "like" => 1.0,
            "media_open" => 0.9,
            "search" => 1.1,
            "view_expand" => 0.6,
            _ => 0.4,
        };

        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO interaction_events (event_id, post_id, author_pubkey, event_type, media_type, dwell_ms, keywords_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                event_id,
                signal.post_id,
                signal.author_pubkey,
                signal.event_type,
                signal.media_type,
                signal.dwell_ms,
                kw_json,
                now
            ],
        )?;

        if settings.learning_enabled {
            for kw in &signal.keywords {
                let clean = kw.trim().to_lowercase();
                if clean.chars().count() < 2 {
                    continue;
                }
                let existing: Option<(f64, String)> = tx
                    .query_row(
                        "SELECT weight, source FROM user_interests WHERE keyword = ?1",
                        params![clean],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                match existing {
                    Some((cur_w, cur_src)) => {
                        let next_w = (cur_w + delta).clamp(-3.0, 10.0);
                        tx.execute(
                            "UPDATE user_interests SET weight = ?1, source = ?2, updated_at = ?3 WHERE keyword = ?4",
                            params![next_w, cur_src, now, clean],
                        )?;
                    }
                    None => {
                        let init_w = delta.clamp(-3.0, 10.0);
                        tx.execute(
                            "INSERT INTO user_interests (keyword, weight, source, updated_at)
                             VALUES (?1, ?2, 'learned', ?3)",
                            params![clean, init_w, now],
                        )?;
                    }
                }
            }
        }

        tx.commit()?;
        Ok(())
    }

    /// 讀取近期本機互動訊號紀錄（供推薦引擎計算作者親密度與媒體偏好）。
    pub fn list_recent_interactions(&self, limit: usize) -> Result<Vec<(InteractionSignal, i64)>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT post_id, author_pubkey, event_type, media_type, dwell_ms, keywords_json, created_at
             FROM interaction_events ORDER BY created_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            let kw_str: String = r.get(5)?;
            let keywords: Vec<String> = serde_json::from_str(&kw_str).unwrap_or_default();
            Ok((
                InteractionSignal {
                    post_id: r.get(0)?,
                    author_pubkey: r.get(1)?,
                    event_type: r.get(2)?,
                    media_type: r.get(3)?,
                    dwell_ms: r.get(4)?,
                    keywords,
                },
                r.get::<_, i64>(6)?,
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 統計本機累積互動訊號總筆數。
    pub fn count_interactions(&self) -> Result<usize> {
        let conn = self.lock_conn()?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM interaction_events", [], |r| r.get(0))?;
        Ok(count as usize)
    }

    /// 一鍵清空所有瀏覽習慣學習紀錄與學習關鍵字（保留使用者手動設定的關鍵字）。
    pub fn clear_learning_history(&self) -> Result<()> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM interaction_events", [])?;
        tx.execute("DELETE FROM user_interests WHERE source = 'learned'", [])?;
        tx.commit()?;
        Ok(())
    }

    /// 回傳主資料庫路徑（供內部重新掛載使用）。
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn map_post_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Post> {
        let links_str: String = row.get(4)?;
        let links: Vec<LinkItem> = serde_json::from_str(&links_str).unwrap_or_default();
        let is_local: i64 = row.get(7)?;
        let visibility: String = row.get(8)?;
        let tags_str: String = row.get(9)?;
        let tags: Vec<String> = serde_json::from_str(&tags_str).unwrap_or_default();
        let updated_at: i64 = row.get(10).unwrap_or(0);
        Ok(Post {
            post_id: row.get(0)?,
            author_pubkey: row.get(1)?,
            author_name: row.get(2)?,
            content_text: row.get(3)?,
            links,
            media: Vec::new(),
            created_at: row.get(5)?,
            signature: row.get(6)?,
            visibility,
            tags,
            updated_at,
            source: if is_local == 1 {
                PostSource::Local
            } else {
                PostSource::Cached
            },
        })
    }

    fn attach_media_to_posts(conn: &Connection, posts: &mut [Post]) -> Result<()> {
        if posts.is_empty() {
            return Ok(());
        }
        let mut map: HashMap<String, Vec<MediaAsset>> = HashMap::new();
        let mut stmt = conn.prepare(
            "SELECT media_id, post_id, media_type, mime_type, file_name, local_path, file_hash, size_bytes
             FROM media_assets",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(MediaAsset {
                media_id: r.get(0)?,
                post_id: r.get(1)?,
                media_type: r.get(2)?,
                mime_type: r.get(3)?,
                file_name: r.get(4)?,
                local_path: r.get(5)?,
                file_hash: r.get(6)?,
                size_bytes: r.get::<_, i64>(7)? as u64,
            })
        })?;
        for row in rows {
            let asset = row?;
            map.entry(asset.post_id.clone()).or_default().push(asset);
        }
        for p in posts {
            if let Some(assets) = map.remove(&p.post_id) {
                p.media = assets;
            }
        }
        Ok(())
    }

    /// 讀取本機已發佈的公開貼文（供好友在「為你推薦」進行無伺服器二跳探索）。
    pub fn list_public_local_posts(&self, limit: usize) -> Result<Vec<Post>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT post_id, author_pubkey, author_name, content_text, links_json, created_at, signature, is_local, visibility, tags_json, updated_at
             FROM posts
             WHERE is_local = 1 AND visibility = 'public'
             ORDER BY created_at DESC
             LIMIT ?1",
        )?;
        let mut posts = stmt
            .query_map(params![limit as i64], Self::map_post_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Self::attach_media_to_posts(&conn, &mut posts)?;
        Ok(posts)
    }

    /// 讀取本機已快取之好友公開貼文（當快取模式開啟時，支援跨網非同時上線的公開探索推薦）。
    pub fn list_cached_public_posts(&self, limit: usize) -> Result<Vec<Post>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT post_id, author_pubkey, author_name, content_text, links_json, created_at, signature, is_local, visibility, tags_json, updated_at
             FROM posts
             WHERE is_local = 0 AND visibility = 'public'
             ORDER BY created_at DESC
             LIMIT ?1",
        )?;
        let mut posts = stmt
            .query_map(params![limit as i64], Self::map_post_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Self::attach_media_to_posts(&conn, &mut posts)?;
        Ok(posts)
    }
}

/// 從貼文或留言內文自動偵測並擷取 `http://` 與 `https://` 超連結網址。
pub fn extract_links_from_text(text: &str) -> Vec<LinkItem> {
    let mut links: Vec<LinkItem> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    for part in text.split(|c: char| c.is_whitespace() || ('\u{4E00}'..='\u{9FFF}').contains(&c)) {
        if let Some(pos) = part.find("https://").or_else(|| part.find("http://")) {
            let candidate = &part[pos..];
            let trimmed = candidate.trim_end_matches(|c: char| {
                matches!(
                    c,
                    '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '\''
                        | '。' | '，' | '；' | '：' | '！' | '？' | '）' | '」' | '』' | '、'
                )
            });
            if trimmed.len() > "https://".len() && seen.insert(trimmed.to_string()) {
                links.push(LinkItem {
                    url: trimmed.to_string(),
                    title: trimmed.to_string(),
                    description: None,
                });
            }
        }
    }
    links
}

fn merge_links_with_extracted(explicit: Vec<LinkItem>, text: &str) -> Vec<LinkItem> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for l in explicit.into_iter().chain(extract_links_from_text(text)) {
        let u = l.url.trim().to_string();
        if !u.is_empty() && seen.insert(u.clone()) {
            out.push(LinkItem {
                url: u,
                title: l.title,
                description: l.description,
            });
        }
    }
    out
}

/// 從貼文內文擷取 `#話題標籤`（支援繁體中文與英文）。
pub fn extract_hashtags_from_text(text: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        if ch == '#' {
            let mut tag = String::new();
            while let Some(&(_, next_ch)) = chars.peek() {
                if next_ch.is_alphanumeric() || next_ch == '_' || next_ch == '-' || ('\u{4E00}'..='\u{9FFF}').contains(&next_ch) {
                    tag.push(next_ch);
                    chars.next();
                } else {
                    break;
                }
            }
            let clean = tag.trim().to_lowercase();
            if !clean.is_empty() && !tags.contains(&clean) {
                tags.push(clean);
            }
        }
    }
    tags
}
