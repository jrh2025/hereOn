//! Hereon 本機 SQLite 儲存層：依領域拆分為結構建置、身分救援、好友分圈、貼文搜尋、私訊、推薦與備份子模組。

mod backup;
mod identity;
mod messages;
mod peers;
mod posts;
mod recommender;
mod schema;

use crate::error::{HereonError, Result};
use crate::models::{Comment, LinkItem, Post, PostTombstone, Reaction};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub type LocalSyncBundle = (Vec<Post>, Vec<Comment>, Vec<Reaction>, Vec<PostTombstone>);

/// 管理本機單一 SQLite 檔案（hereon.db）與分離式多媒體目錄（media/、peer_cache/）。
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
    pub(super) fn lock_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| HereonError::Db(rusqlite::Error::InvalidQuery))
    }

    /// 回傳主資料庫路徑（供內部重新掛載使用）。
    pub fn db_path(&self) -> &Path {
        &self.db_path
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
                    '.' | ','
                        | ';'
                        | ':'
                        | '!'
                        | '?'
                        | ')'
                        | ']'
                        | '}'
                        | '"'
                        | '\''
                        | '。'
                        | '，'
                        | '；'
                        | '：'
                        | '！'
                        | '？'
                        | '）'
                        | '」'
                        | '』'
                        | '、'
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

pub(super) fn merge_links_with_extracted(explicit: Vec<LinkItem>, text: &str) -> Vec<LinkItem> {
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
                if next_ch.is_alphanumeric()
                    || next_ch == '_'
                    || next_ch == '-'
                    || ('\u{4E00}'..='\u{9FFF}').contains(&next_ch)
                {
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
