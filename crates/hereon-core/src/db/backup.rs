use super::LocalStore;
use crate::crypto::{decrypt_bytes_with_password, encrypt_bytes_with_password};
use crate::error::{HereonError, Result};
use rusqlite::Connection;
use std::io::{Read, Write};
use std::path::Path;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

impl LocalStore {
    /// 一鍵匯出單檔加密個人資產備份（`.hereon-backup`：內含一致性 SQLite 熱備份與本機媒體資料夾）。
    pub fn export_encrypted_backup(&self, password: &str) -> Result<Vec<u8>> {
        if password.is_empty() {
            return Err(HereonError::InvalidInput(
                "匯出備份密碼不可為空".to_string(),
            ));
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
            let options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

            zip.start_file("hereon.db", options)
                .map_err(|e| HereonError::Backup(format!("寫入備份資料庫失敗：{e}")))?;
            let db_bytes = std::fs::read(&snapshot_path)?;
            zip.write_all(&db_bytes)?;

            if self.media_dir.exists() {
                for entry in std::fs::read_dir(&self.media_dir)? {
                    let entry = entry?;
                    let path = entry.path();
                    if path.is_file()
                        && let Some(name) = path.file_name().and_then(|s| s.to_str())
                    {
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
                return Err(HereonError::Backup(
                    "備份資料庫內無有效身分資料".to_string(),
                ));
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
        std::fs::copy(
            stage_dir.join("hereon.db"),
            target_data_dir.join("hereon.db"),
        )?;

        for entry in std::fs::read_dir(stage_dir.join("media"))? {
            let entry = entry?;
            if entry.path().is_file()
                && let Some(name) = entry.path().file_name()
            {
                std::fs::copy(entry.path(), target_data_dir.join("media").join(name))?;
            }
        }

        let _ = std::fs::remove_dir_all(&stage_dir);
        Ok(())
    }
}
