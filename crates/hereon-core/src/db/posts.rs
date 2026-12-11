use super::{
    LocalStore, LocalSyncBundle, extract_hashtags_from_text, extract_links_from_text,
    merge_links_with_extracted,
};
use crate::crypto::{
    pubkey_hex, sha256_hex, sign_comment, sign_comment_tombstone, sign_post, sign_reaction,
    sign_tombstone, verify_comment, verify_comment_tombstone, verify_post, verify_reaction,
    verify_tombstone,
};
use crate::error::{HereonError, Result};
use crate::models::{
    Comment, CommentTombstone, LinkItem, MediaAsset, Post, PostSource, PostTombstone, Reaction,
};
use chrono::Utc;
use ed25519_dalek::SigningKey;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;

impl LocalStore {
    pub(super) fn store_media_blob(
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
            .filter(|s| {
                !s.is_empty() && s.len() <= 8 && s.chars().all(|c| c.is_ascii_alphanumeric())
            })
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
            return Err(HereonError::Auth(
                "只有發佈本人可以編輯這則貼文".to_string(),
            ));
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
            return Err(HereonError::Crypto(
                "遠端貼文 Ed25519 數位簽章驗證失敗".to_string(),
            ));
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
            && (is_local == 1
                || prev_author != post.author_pubkey
                || prev_updated > post.updated_at)
        {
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
                return Err(HereonError::Auth(
                    "僅原作者本人有權簽章刪除該貼文".to_string(),
                ));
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
            return Err(HereonError::InvalidInput(
                "請輸入留言內容、表情或相片影片".to_string(),
            ));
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
            return Err(HereonError::Auth(
                "只有留言本人可以編輯這則留言".to_string(),
            ));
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
                return Err(HereonError::Auth(
                    "只有留言本人可以刪除這則留言".to_string(),
                ));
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
            tx.execute(
                "DELETE FROM reactions WHERE post_id = ?1",
                params![reaction_target],
            )?;
            tx.execute(
                "DELETE FROM comment_media_assets WHERE comment_id = ?1",
                params![comment_id],
            )?;
            tx.execute(
                "DELETE FROM comments WHERE comment_id = ?1",
                params![comment_id],
            )?;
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
                tx.execute(
                    "DELETE FROM reactions WHERE post_id = ?1",
                    params![reaction_target],
                )?;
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
            && (prev_author != comment.author_pubkey || prev_updated > comment.updated_at)
        {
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
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, i64>(2)?,
                        ))
                    },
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
            .query_map(
                params![own_pubkey, min_ts, limit as i64],
                Self::map_post_row,
            )?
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
            && !a.local_path.is_empty()
        {
            let full = self.data_dir.join(&a.local_path);
            if full.exists() {
                return Ok(Some((a, full)));
            }
        }
        Ok(None)
    }

    /// 僅查詢本機發佈之媒體（供遠端讀取時驗證該媒體確屬本機 `is_local = 1`，涵蓋貼文、留言、私訊與頭像封面）。
    pub fn find_local_own_media_file(
        &self,
        media_id: &str,
    ) -> Result<Option<(MediaAsset, PathBuf)>> {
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

    pub(super) fn map_post_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Post> {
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

    pub(super) fn attach_media_to_posts(conn: &Connection, posts: &mut [Post]) -> Result<()> {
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
