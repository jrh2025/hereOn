//! Hereon 核心錯誤型別定義。

use thiserror::Error;

/// Hereon 核心操作可能回傳的錯誤列舉。
#[derive(Debug, Error)]
pub enum HereonError {
    /// SQLite 資料庫操作錯誤。
    #[error("資料庫錯誤：{0}")]
    Db(#[from] rusqlite::Error),

    /// 檔案系統或 I/O 操作錯誤。
    #[error("I/O 錯誤：{0}")]
    Io(#[from] std::io::Error),

    /// 密碼學金鑰、雜湊或加解密錯誤。
    #[error("密碼學錯誤：{0}")]
    Crypto(String),

    /// 密碼驗證失敗或未經授權之存取。
    #[error("驗證失敗：{0}")]
    Auth(String),

    /// 找不到目標資源（貼文、好友、媒體等）。
    #[error("找不到資源：{0}")]
    NotFound(String),

    /// 使用者輸入或協定欄位格式不合法。
    #[error("輸入不合法：{0}")]
    InvalidInput(String),

    /// P2P 連線、同步或傳輸協定錯誤。
    #[error("點對點通訊錯誤：{0}")]
    P2p(String),

    /// 加密備份封裝或還原錯誤。
    #[error("備份作業錯誤：{0}")]
    Backup(String),

    /// JSON 序列化或反序列化錯誤。
    #[error("資料格式錯誤：{0}")]
    Serialization(#[from] serde_json::Error),
}

/// Hereon 核心統一結果型別。
pub type Result<T> = std::result::Result<T, HereonError>;
