use super::{LocalStore, merge_links_with_extracted};
use crate::crypto::{
    pubkey_hex, sign_direct_message, sign_dm_tombstone, verify_direct_message, verify_dm_tombstone,
};
use crate::error::{HereonError, Result};
use crate::models::{DirectMessage, DmTombstone, LinkItem, MediaAsset};
use chrono::Utc;
use ed25519_dalek::SigningKey;
use rusqlite::{OptionalExtension, params};
use std::collections::HashMap;
use uuid::Uuid;

impl LocalStore {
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

                stmt.query_map(params![clean_peer], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?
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
}
