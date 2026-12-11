use super::LocalStore;
use crate::error::{HereonError, Result};
use crate::models::{FilterRule, InteractionSignal, UserInterest};
use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

impl LocalStore {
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
            return Err(HereonError::InvalidInput(
                "不支援的篩選規則類型".to_string(),
            ));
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
    pub fn upsert_user_interest(
        &self,
        keyword: &str,
        weight: f64,
        source: &str,
    ) -> Result<UserInterest> {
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
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM interaction_events", [], |r| r.get(0))?;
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
}
