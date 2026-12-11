use super::LocalStore;
use crate::error::Result;
use rusqlite::Connection;

impl LocalStore {
    pub(super) fn init_schema(conn: &Connection) -> Result<()> {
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
        let circle_count: i64 = conn.query_row("SELECT COUNT(*) FROM circles", [], |r| r.get(0))?;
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
}
