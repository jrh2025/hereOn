use super::LocalStore;
use crate::crypto::{
    decrypt_secret_key, decrypt_secret_with_recovery_key, decrypt_secret_with_security_answer,
    encrypt_secret_key, encrypt_secret_with_recovery_key, encrypt_secret_with_security_answer,
    generate_recovery_key, generate_secret_bytes, pubkey_hex, signing_key_from_bytes,
};
use crate::error::{HereonError, Result};
use crate::models::{
    AppSettings, EncryptedKeyBlob, IdentityInfo, MediaAsset, ProfileDetails, ProfileField,
    RecoveryStatus,
};
use chrono::Utc;
use ed25519_dalek::SigningKey;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use uuid::Uuid;

type RecoveryStatusRow = (Option<String>, Option<i64>, String, Option<String>, String);

impl LocalStore {
    /// 檢查本機是否已建立去中心化身分。
    pub fn has_identity(&self) -> Result<bool> {
        let conn = self.lock_conn()?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM local_identity WHERE id = 1",
            [],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    /// 初始化全新本機 Ed25519 身分金鑰，並以 Argon2id + XChaCha20-Poly1305 加密儲存。
    pub fn init_identity(
        &self,
        display_name: &str,
        password: &str,
    ) -> Result<(IdentityInfo, SigningKey)> {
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

    pub(super) fn parse_profile_json(
        raw: Option<&str>,
        fallback_bio: Option<&str>,
    ) -> ProfileDetails {
        let mut profile: ProfileDetails = raw
            .and_then(|s| serde_json::from_str::<ProfileDetails>(s).ok())
            .unwrap_or_default();
        if profile.bio.value.trim().is_empty()
            && let Some(fb) = fallback_bio
            && !fb.trim().is_empty()
        {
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

        let Some((pubkey, priv_json, display_name, bio, profile_json, created_at, updated_at)) =
            row
        else {
            return Err(HereonError::NotFound(
                "尚未建立本機去中心化身分".to_string(),
            ));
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
                return Err(HereonError::NotFound(
                    "尚未建立本機去中心化身分".to_string(),
                ));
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
                return Err(HereonError::NotFound(
                    "尚未建立本機去中心化身分".to_string(),
                ));
            };
            tuple
        };
        let Some(sec_json) = sec_json_opt.filter(|s| !s.is_empty() && !sec_q.trim().is_empty())
        else {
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
                return Err(HereonError::InvalidInput(
                    "不支援的個人圖片類型".to_string(),
                ));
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
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;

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
                    if new_settings.strict_ephemeral_mode {
                        "true"
                    } else {
                        "false"
                    }
                    .to_string(),
                ),
                (
                    "cache_peer_posts",
                    if new_settings.cache_peer_posts {
                        "true"
                    } else {
                        "false"
                    }
                    .to_string(),
                ),
                (
                    "direct_only_p2p",
                    if new_settings.direct_only_p2p {
                        "true"
                    } else {
                        "false"
                    }
                    .to_string(),
                ),
                (
                    "learning_enabled",
                    if new_settings.learning_enabled {
                        "true"
                    } else {
                        "false"
                    }
                    .to_string(),
                ),
                ("preferred_media", new_settings.preferred_media.clone()),
                (
                    "rec_freshness_weight",
                    new_settings.rec_freshness_weight.to_string(),
                ),
                (
                    "rec_interest_weight",
                    new_settings.rec_interest_weight.to_string(),
                ),
                (
                    "rec_media_weight",
                    new_settings.rec_media_weight.to_string(),
                ),
                (
                    "rec_affinity_weight",
                    new_settings.rec_affinity_weight.to_string(),
                ),
                (
                    "allow_friend_recommendations",
                    if new_settings.allow_friend_recommendations {
                        "true"
                    } else {
                        "false"
                    }
                    .to_string(),
                ),
                (
                    "ai_control_enabled",
                    if new_settings.ai_control_enabled {
                        "true"
                    } else {
                        "false"
                    }
                    .to_string(),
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
}
