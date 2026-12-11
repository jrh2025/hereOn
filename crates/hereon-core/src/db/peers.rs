use super::LocalStore;
use crate::crypto::{verify_friend_accept, verify_friend_request};
use crate::error::{HereonError, Result};
use crate::models::{
    Circle, Peer, ProfileDetails, RelationshipStatus, SignedFriendAccept, SignedFriendRequest,
};
use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use std::collections::HashMap;

impl LocalStore {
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
            return Err(HereonError::InvalidInput(
                "分圈名稱無效或為系統保留字".to_string(),
            ));
        }
        let color = color.unwrap_or("#C85A32").trim();
        let conn = self.lock_conn()?;
        let max_order: i64 = conn.query_row(
            "SELECT COALESCE(MAX(sort_order), 0) FROM circles",
            [],
            |r| r.get(0),
        )?;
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
            return Err(HereonError::InvalidInput(
                "「預設」分圈不可刪除".to_string(),
            ));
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
                } else if status == RelationshipStatus::IncomingPending
                    || status == RelationshipStatus::Accepted
                {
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
            return Err(HereonError::Crypto(
                "好友邀請 Ed25519 數位簽章驗證失敗".to_string(),
            ));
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
                    return Err(HereonError::Auth(
                        "該節點已被封鎖，拒收好友邀請".to_string(),
                    ));
                }
                if status == RelationshipStatus::OutgoingPending
                    || status == RelationshipStatus::Accepted
                {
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
    pub fn touch_peer_connected(&self, peer_pubkey: &str, ticket_json: Option<&str>) -> Result<()> {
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
        Ok(
            matches!(allowed, Some((1, rel)) if RelationshipStatus::from_str_lossy(&rel) == RelationshipStatus::Accepted),
        )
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
                status == RelationshipStatus::Blocked
                    || (status == RelationshipStatus::Accepted && allowed == 0)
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
        let mut cstmt = conn.prepare(
            "SELECT peer_pubkey, circle_name FROM peer_circles ORDER BY circle_name ASC",
        )?;
        let crows =
            cstmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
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
        conn.execute(
            "DELETE FROM peers WHERE peer_pubkey = ?1",
            params![clean_pk],
        )?;
        Ok(())
    }
}
