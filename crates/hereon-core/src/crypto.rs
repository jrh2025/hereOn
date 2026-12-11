//! Hereon 密碼學模組：Ed25519 身分金鑰、數位簽章驗證、Argon2id + XChaCha20-Poly1305 加密與 SHA-256 校驗。

use crate::error::{HereonError, Result};
use crate::models::{
    Comment, CommentTombstone, DirectMessage, DmTombstone, EncryptedKeyBlob, LanBeacon, LinkItem,
    MediaAsset, PeerTicket, Post, PostTombstone, Reaction, SignedFriendAccept, SignedFriendRequest,
    SignedViewReceipt,
};
use argon2::Argon2;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

/// 常數時間比較兩個秘密字串或驗證權杖，防止計時側通道（Timing Attack）。
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// 加密備份檔魔術標頭，用於驗證檔案格式與版本。
const BACKUP_MAGIC: &[u8; 10] = b"HEREONBK01";

/// 易讀無混淆緊急救援碼字元集（32 字元，排除 `0`/`1`/`I`/`O`）。
const RECOVERY_ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

/// 使用作業系統密碼學亂數產生器產生 32 位元組隨機私鑰種子。
pub fn generate_secret_bytes() -> Result<[u8; 32]> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| HereonError::Crypto(format!("產生隨機金鑰失敗：{e}")))?;
    Ok(bytes)
}

/// 產生指定長度的密碼學隨機位元組。
pub fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|e| HereonError::Crypto(format!("產生隨機數失敗：{e}")))?;
    Ok(buf)
}

/// 由 32 位元組種子建立 Ed25519 `SigningKey`。
pub fn signing_key_from_bytes(secret: &[u8; 32]) -> SigningKey {
    SigningKey::from_bytes(secret)
}

/// 取得 Ed25519 公鑰的小寫十六進位字串（64 字元）。
pub fn pubkey_hex(signing_key: &SigningKey) -> String {
    hex::encode(signing_key.verifying_key().to_bytes())
}

/// 從 64 字元十六進位字串解析 Ed25519 驗證公鑰。
pub fn verifying_key_from_hex(pubkey_hex: &str) -> Result<VerifyingKey> {
    let raw = hex::decode(pubkey_hex.trim())
        .map_err(|e| HereonError::Crypto(format!("公鑰 Hex 解碼失敗：{e}")))?;
    let arr: [u8; 32] = raw
        .try_into()
        .map_err(|_| HereonError::Crypto("公鑰長度必須為 32 位元組".to_string()))?;
    VerifyingKey::from_bytes(&arr)
        .map_err(|e| HereonError::Crypto(format!("無效的 Ed25519 公鑰：{e}")))
}

/// 使用 Argon2id 從使用者密碼與鹽值衍生 32 位元組對稱金鑰（離開作用域自動清零）。
fn derive_key_from_password(password: &str, salt: &[u8; 16]) -> Result<Zeroizing<[u8; 32]>> {
    let mut out = Zeroizing::new([0u8; 32]);
    Argon2::default()
        .hash_password_into(password.as_bytes(), salt, &mut *out)
        .map_err(|e| HereonError::Crypto(format!("Argon2id 金鑰衍生失敗：{e}")))?;
    Ok(out)
}

/// 以 Argon2id + XChaCha20-Poly1305 加密本機私鑰。
pub fn encrypt_secret_key(secret: &[u8; 32], password: &str) -> Result<EncryptedKeyBlob> {
    if password.is_empty() {
        return Err(HereonError::InvalidInput("保護密碼不可為空".to_string()));
    }
    let salt: [u8; 16] = random_bytes()?;
    let nonce_bytes: [u8; 24] = random_bytes()?;
    let derived = derive_key_from_password(password, &salt)?;

    let cipher = XChaCha20Poly1305::new((&*derived).into());
    let nonce = XNonce::from(nonce_bytes);
    let ciphertext = cipher
        .encrypt(&nonce, secret.as_ref())
        .map_err(|e| HereonError::Crypto(format!("私鑰加密失敗：{e}")))?;

    Ok(EncryptedKeyBlob {
        kdf: "argon2id-v1".to_string(),
        salt_hex: hex::encode(salt),
        nonce_hex: hex::encode(nonce_bytes),
        ciphertext_hex: hex::encode(ciphertext),
    })
}

/// 以使用者密碼解密本機私鑰；若密碼錯誤回傳 `HereonError::Auth`。
pub fn decrypt_secret_key(blob: &EncryptedKeyBlob, password: &str) -> Result<[u8; 32]> {
    let salt_vec = hex::decode(&blob.salt_hex)
        .map_err(|e| HereonError::Crypto(format!("鹽值解析失敗：{e}")))?;
    let salt: [u8; 16] = salt_vec
        .try_into()
        .map_err(|_| HereonError::Crypto("鹽值長度異常".to_string()))?;

    let nonce_vec = hex::decode(&blob.nonce_hex)
        .map_err(|e| HereonError::Crypto(format!("Nonce 解析失敗：{e}")))?;
    let nonce_arr: [u8; 24] = nonce_vec
        .try_into()
        .map_err(|_| HereonError::Crypto("Nonce 長度異常".to_string()))?;

    let ciphertext = hex::decode(&blob.ciphertext_hex)
        .map_err(|e| HereonError::Crypto(format!("密文解析失敗：{e}")))?;

    let derived = derive_key_from_password(password, &salt)?;
    let cipher = XChaCha20Poly1305::new((&*derived).into());
    let nonce = XNonce::from(nonce_arr);
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(&nonce, ciphertext.as_ref())
            .map_err(|_| HereonError::Auth("本機保護密碼錯誤，無法解鎖私鑰".to_string()))?,
    );

    let secret: [u8; 32] = plaintext
        .as_slice()
        .try_into()
        .map_err(|_| HereonError::Crypto("解密後的私鑰長度異常".to_string()))?;
    Ok(secret)
}

/// 產生高熵且易讀無混淆的 24 碼緊急救援碼（格式：`HRN1-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX`）。
pub fn generate_recovery_key() -> Result<String> {
    let raw = random_bytes::<15>()?;
    let mut chars = String::with_capacity(24);
    for chunk in raw.as_chunks::<5>().0 {
        let val = ((chunk[0] as u64) << 32)
            | ((chunk[1] as u64) << 24)
            | ((chunk[2] as u64) << 16)
            | ((chunk[3] as u64) << 8)
            | (chunk[4] as u64);
        for i in 0..8 {
            let idx = ((val >> ((7 - i) * 5)) & 0x1f) as usize;
            chars.push(RECOVERY_ALPHABET[idx] as char);
        }
    }
    let grouped = chars
        .as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("-");
    Ok(format!("HRN1-{grouped}"))
}

/// 正規化使用者輸入的緊急救援碼（忽略大小寫、空白、連字號與前綴）。
pub fn normalize_recovery_key(raw: &str) -> Result<String> {
    let cleaned: String = raw
        .trim()
        .to_ascii_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    let body = cleaned.strip_prefix("HRN1").unwrap_or(&cleaned);
    if body.len() != 24 || !body.bytes().all(|b| RECOVERY_ALPHABET.contains(&b)) {
        return Err(HereonError::InvalidInput(
            "救援碼格式不正確，請確認是否完整貼上 HRN1-... 共 24 碼".to_string(),
        ));
    }
    Ok(format!("hereon-recovery-v1:{body}"))
}

/// 正規化安全問題答案（去除頭尾空白、連續空白壓為單一空白、轉小寫）。
pub fn normalize_security_answer(raw: &str) -> Result<String> {
    let norm = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if norm.is_empty() {
        return Err(HereonError::InvalidInput(
            "安全問題答案不可為空".to_string(),
        ));
    }
    Ok(format!("hereon-secqa-v1:{norm}"))
}

/// 使用緊急救援碼加密同一份本機私鑰（作為忘記主密碼時的獨立救援槽位）。
pub fn encrypt_secret_with_recovery_key(
    secret: &[u8; 32],
    recovery_key: &str,
) -> Result<EncryptedKeyBlob> {
    let norm = normalize_recovery_key(recovery_key)?;
    encrypt_secret_key(secret, &norm)
}

/// 使用緊急救援碼解密本機私鑰。
pub fn decrypt_secret_with_recovery_key(
    blob: &EncryptedKeyBlob,
    recovery_key: &str,
) -> Result<[u8; 32]> {
    let norm = normalize_recovery_key(recovery_key)?;
    decrypt_secret_key(blob, &norm).map_err(|err| match err {
        HereonError::Auth(_) => HereonError::Auth("救援碼不正確，無法解鎖原身分金鑰".to_string()),
        other => other,
    })
}

/// 使用安全提示問題答案加密同一份本機私鑰。
pub fn encrypt_secret_with_security_answer(
    secret: &[u8; 32],
    answer: &str,
) -> Result<EncryptedKeyBlob> {
    let norm = normalize_security_answer(answer)?;
    encrypt_secret_key(secret, &norm)
}

/// 使用安全提示問題答案解密本機私鑰。
pub fn decrypt_secret_with_security_answer(
    blob: &EncryptedKeyBlob,
    answer: &str,
) -> Result<[u8; 32]> {
    let norm = normalize_security_answer(answer)?;
    decrypt_secret_key(blob, &norm).map_err(|err| match err {
        HereonError::Auth(_) => HereonError::Auth("安全問題答案不正確，請重新確認".to_string()),
        other => other,
    })
}

/// 使用密碼加密任意二進位資料（供 `.hereon-backup` 匯出使用）。
pub fn encrypt_bytes_with_password(plaintext: &[u8], password: &str) -> Result<Vec<u8>> {
    if password.is_empty() {
        return Err(HereonError::InvalidInput("備份密碼不可為空".to_string()));
    }
    let salt: [u8; 16] = random_bytes()?;
    let nonce_bytes: [u8; 24] = random_bytes()?;
    let key = derive_key_from_password(password, &salt)?;

    let cipher = XChaCha20Poly1305::new((&*key).into());
    let nonce = XNonce::from(nonce_bytes);
    let ciphertext = cipher
        .encrypt(&nonce, plaintext)
        .map_err(|e| HereonError::Backup(format!("備份資料加密失敗：{e}")))?;

    let mut out = Vec::with_capacity(BACKUP_MAGIC.len() + 16 + 24 + ciphertext.len());
    out.extend_from_slice(BACKUP_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// 解密 `.hereon-backup` 檔案位元組；若格式不符或密碼錯誤回傳明確錯誤。
pub fn decrypt_bytes_with_password(encrypted: &[u8], password: &str) -> Result<Vec<u8>> {
    let header_len = BACKUP_MAGIC.len() + 16 + 24;
    if encrypted.len() <= header_len || &encrypted[..BACKUP_MAGIC.len()] != BACKUP_MAGIC {
        return Err(HereonError::Backup(
            "無效的 Hereon 備份檔案格式".to_string(),
        ));
    }

    let salt_start = BACKUP_MAGIC.len();
    let nonce_start = salt_start + 16;
    let cipher_start = nonce_start + 24;

    let salt: [u8; 16] = encrypted[salt_start..nonce_start]
        .try_into()
        .map_err(|_| HereonError::Backup("備份鹽值毀損".to_string()))?;
    let nonce_arr: [u8; 24] = encrypted[nonce_start..cipher_start]
        .try_into()
        .map_err(|_| HereonError::Backup("備份 Nonce 毀損".to_string()))?;
    let key = derive_key_from_password(password, &salt)?;

    let cipher = XChaCha20Poly1305::new((&*key).into());
    let nonce = XNonce::from(nonce_arr);
    cipher
        .decrypt(&nonce, &encrypted[cipher_start..])
        .map_err(|_| HereonError::Auth("備份密碼錯誤或備份檔案已受損".to_string()))
}

/// 計算記憶體資料的 SHA-256 十六進位雜湊值。
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

/// 以串流方式計算大型檔案的 SHA-256 十六進位雜湊值。
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[derive(Serialize)]
struct CanonicalMediaDigest<'a> {
    media_id: &'a str,
    media_type: &'a str,
    mime_type: &'a str,
    file_hash: &'a str,
    size_bytes: u64,
}

#[derive(Serialize)]
struct CanonicalPostPayloadV1<'a> {
    domain: &'a str,
    post_id: &'a str,
    author_pubkey: &'a str,
    author_name: &'a str,
    content_text: &'a str,
    links: &'a [LinkItem],
    media: Vec<CanonicalMediaDigest<'a>>,
    created_at: i64,
}

#[derive(Serialize)]
struct CanonicalPostPayloadV2<'a> {
    domain: &'a str,
    post_id: &'a str,
    author_pubkey: &'a str,
    author_name: &'a str,
    content_text: &'a str,
    links: &'a [LinkItem],
    media: Vec<CanonicalMediaDigest<'a>>,
    visibility: &'a str,
    tags: &'a [String],
    created_at: i64,
}

#[derive(Serialize)]
struct CanonicalPostPayloadV3<'a> {
    domain: &'a str,
    post_id: &'a str,
    author_pubkey: &'a str,
    author_name: &'a str,
    content_text: &'a str,
    links: &'a [LinkItem],
    media: Vec<CanonicalMediaDigest<'a>>,
    visibility: &'a str,
    tags: &'a [String],
    created_at: i64,
    updated_at: i64,
}

#[derive(Serialize)]
struct CanonicalTombstonePayload<'a> {
    domain: &'a str,
    post_id: &'a str,
    author_pubkey: &'a str,
    deleted_at: i64,
}

#[derive(Serialize)]
struct CanonicalCommentTombstonePayload<'a> {
    domain: &'a str,
    comment_id: &'a str,
    post_id: &'a str,
    author_pubkey: &'a str,
    deleted_at: i64,
}

#[derive(Serialize)]
struct CanonicalDmTombstonePayload<'a> {
    domain: &'a str,
    msg_id: &'a str,
    sender_pubkey: &'a str,
    recipient_pubkey: &'a str,
    deleted_at: i64,
}

#[derive(Serialize)]
struct CanonicalViewReceiptPayload<'a> {
    domain: &'a str,
    post_id: &'a str,
    viewer_pubkey: &'a str,
    viewed_at: i64,
}

#[derive(Serialize)]
struct CanonicalCommentPayload<'a> {
    domain: &'a str,
    comment_id: &'a str,
    post_id: &'a str,
    author_pubkey: &'a str,
    author_name: &'a str,
    content_text: &'a str,
    created_at: i64,
}

#[derive(Serialize)]
struct CanonicalCommentPayloadV2<'a> {
    domain: &'a str,
    comment_id: &'a str,
    post_id: &'a str,
    author_pubkey: &'a str,
    author_name: &'a str,
    content_text: &'a str,
    links: &'a [LinkItem],
    media: Vec<CanonicalMediaDigest<'a>>,
    created_at: i64,
    updated_at: i64,
}

#[derive(Serialize)]
struct CanonicalReactionPayload<'a> {
    domain: &'a str,
    reaction_id: &'a str,
    post_id: &'a str,
    author_pubkey: &'a str,
    emoji: &'a str,
    active: bool,
    updated_at: i64,
}

fn collect_media_digests_slice(media: &[MediaAsset]) -> Vec<CanonicalMediaDigest<'_>> {
    let mut media_digests: Vec<CanonicalMediaDigest<'_>> = media
        .iter()
        .map(|m| CanonicalMediaDigest {
            media_id: &m.media_id,
            media_type: &m.media_type,
            mime_type: &m.mime_type,
            file_hash: &m.file_hash,
            size_bytes: m.size_bytes,
        })
        .collect();
    media_digests.sort_by(|a, b| a.media_id.cmp(b.media_id));
    media_digests
}

fn collect_media_digests(post: &Post) -> Vec<CanonicalMediaDigest<'_>> {
    collect_media_digests_slice(&post.media)
}

fn post_canonical_bytes_v1(post: &Post) -> Vec<u8> {
    let payload = CanonicalPostPayloadV1 {
        domain: "hereon.post.v1",
        post_id: &post.post_id,
        author_pubkey: &post.author_pubkey,
        author_name: &post.author_name,
        content_text: &post.content_text,
        links: &post.links,
        media: collect_media_digests(post),
        created_at: post.created_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 建立不可竄改的貼文標準簽章位元組（V2：包含文字、連結、媒體雜湊、可見性與話題標籤）。
fn post_canonical_bytes_v2(post: &Post) -> Vec<u8> {
    let vis = if post.visibility.is_empty() {
        "friends"
    } else {
        post.visibility.as_str()
    };
    let payload = CanonicalPostPayloadV2 {
        domain: "hereon.post.v2",
        post_id: &post.post_id,
        author_pubkey: &post.author_pubkey,
        author_name: &post.author_name,
        content_text: &post.content_text,
        links: &post.links,
        media: collect_media_digests(post),
        visibility: vis,
        tags: &post.tags,
        created_at: post.created_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// V3 貼文簽章位元組（新增 `updated_at` 以支援編輯防竄改）。
fn post_canonical_bytes_v3(post: &Post) -> Vec<u8> {
    let vis = if post.visibility.is_empty() {
        "friends"
    } else {
        post.visibility.as_str()
    };
    let payload = CanonicalPostPayloadV3 {
        domain: "hereon.post.v3",
        post_id: &post.post_id,
        author_pubkey: &post.author_pubkey,
        author_name: &post.author_name,
        content_text: &post.content_text,
        links: &post.links,
        media: collect_media_digests(post),
        visibility: vis,
        tags: &post.tags,
        created_at: post.created_at,
        updated_at: post.updated_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 使用作者私鑰簽署貼文並回傳十六進位簽章字串。
pub fn sign_post(signing_key: &SigningKey, post: &Post) -> String {
    let bytes = if post.updated_at > 0 {
        post_canonical_bytes_v3(post)
    } else {
        post_canonical_bytes_v2(post)
    };
    hex::encode(signing_key.sign(&bytes).to_bytes())
}

/// 驗證貼文數位簽章是否真實且未經任何竄改（支援 V3 編輯版本，向下相容 V2 與 V1）。
pub fn verify_post(post: &Post) -> bool {
    let Ok(vk) = verifying_key_from_hex(&post.author_pubkey) else {
        return false;
    };
    let Ok(sig) = decode_signature(&post.signature) else {
        return false;
    };
    if vk.verify(&post_canonical_bytes_v3(post), &sig).is_ok() {
        return true;
    }
    if post.updated_at == 0 {
        let bytes_v2 = post_canonical_bytes_v2(post);
        if vk.verify(&bytes_v2, &sig).is_ok() {
            return true;
        }
        if (post.visibility.is_empty() || post.visibility == "friends") && post.tags.is_empty() {
            let bytes_v1 = post_canonical_bytes_v1(post);
            return vk.verify(&bytes_v1, &sig).is_ok();
        }
    }
    false
}

fn tombstone_canonical_bytes(t: &PostTombstone) -> Vec<u8> {
    let payload = CanonicalTombstonePayload {
        domain: "hereon.tombstone.v1",
        post_id: &t.post_id,
        author_pubkey: &t.author_pubkey,
        deleted_at: t.deleted_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 簽署刪文墓碑宣告。
pub fn sign_tombstone(signing_key: &SigningKey, tombstone: &PostTombstone) -> String {
    let bytes = tombstone_canonical_bytes(tombstone);
    hex::encode(signing_key.sign(&bytes).to_bytes())
}

/// 驗證刪文墓碑簽章是否由原作者發出。
pub fn verify_tombstone(tombstone: &PostTombstone) -> bool {
    let Ok(vk) = verifying_key_from_hex(&tombstone.author_pubkey) else {
        return false;
    };
    let Ok(sig) = decode_signature(&tombstone.signature) else {
        return false;
    };
    let bytes = tombstone_canonical_bytes(tombstone);
    vk.verify(&bytes, &sig).is_ok()
}

fn comment_canonical_bytes(c: &Comment) -> Vec<u8> {
    let payload = CanonicalCommentPayload {
        domain: "hereon.comment.v1",
        comment_id: &c.comment_id,
        post_id: &c.post_id,
        author_pubkey: &c.author_pubkey,
        author_name: &c.author_name,
        content_text: &c.content_text,
        created_at: c.created_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

fn comment_canonical_bytes_v2(c: &Comment) -> Vec<u8> {
    let payload = CanonicalCommentPayloadV2 {
        domain: "hereon.comment.v2",
        comment_id: &c.comment_id,
        post_id: &c.post_id,
        author_pubkey: &c.author_pubkey,
        author_name: &c.author_name,
        content_text: &c.content_text,
        links: &c.links,
        media: collect_media_digests_slice(&c.media),
        created_at: c.created_at,
        updated_at: c.updated_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 簽署留言回覆（涵蓋超連結、圖片／影片與編輯時間）。
pub fn sign_comment(signing_key: &SigningKey, comment: &Comment) -> String {
    let bytes = comment_canonical_bytes_v2(comment);
    hex::encode(signing_key.sign(&bytes).to_bytes())
}

/// 驗證留言回覆簽章（向下相容 V1 純文字留言）。
pub fn verify_comment(comment: &Comment) -> bool {
    let Ok(vk) = verifying_key_from_hex(&comment.author_pubkey) else {
        return false;
    };
    let Ok(sig) = decode_signature(&comment.signature) else {
        return false;
    };
    if vk
        .verify(&comment_canonical_bytes_v2(comment), &sig)
        .is_ok()
    {
        return true;
    }
    if comment.links.is_empty() && comment.media.is_empty() && comment.updated_at == 0 {
        return vk.verify(&comment_canonical_bytes(comment), &sig).is_ok();
    }
    false
}

fn comment_tombstone_canonical_bytes(t: &CommentTombstone) -> Vec<u8> {
    let payload = CanonicalCommentTombstonePayload {
        domain: "hereon.comment_tombstone.v1",
        comment_id: &t.comment_id,
        post_id: &t.post_id,
        author_pubkey: &t.author_pubkey,
        deleted_at: t.deleted_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 簽署刪除留言墓碑。
pub fn sign_comment_tombstone(signing_key: &SigningKey, tombstone: &CommentTombstone) -> String {
    let bytes = comment_tombstone_canonical_bytes(tombstone);
    hex::encode(signing_key.sign(&bytes).to_bytes())
}

/// 驗證刪除留言墓碑簽章。
pub fn verify_comment_tombstone(tombstone: &CommentTombstone) -> bool {
    let Ok(vk) = verifying_key_from_hex(&tombstone.author_pubkey) else {
        return false;
    };
    let Ok(sig) = decode_signature(&tombstone.signature) else {
        return false;
    };
    vk.verify(&comment_tombstone_canonical_bytes(tombstone), &sig)
        .is_ok()
}

fn dm_tombstone_canonical_bytes(t: &DmTombstone) -> Vec<u8> {
    let payload = CanonicalDmTombstonePayload {
        domain: "hereon.dm_tombstone.v1",
        msg_id: &t.msg_id,
        sender_pubkey: &t.sender_pubkey,
        recipient_pubkey: &t.recipient_pubkey,
        deleted_at: t.deleted_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 簽署刪除私訊墓碑。
pub fn sign_dm_tombstone(signing_key: &SigningKey, tombstone: &DmTombstone) -> String {
    let bytes = dm_tombstone_canonical_bytes(tombstone);
    hex::encode(signing_key.sign(&bytes).to_bytes())
}

/// 驗證刪除私訊墓碑簽章。
pub fn verify_dm_tombstone(tombstone: &DmTombstone) -> bool {
    let Ok(vk) = verifying_key_from_hex(&tombstone.sender_pubkey) else {
        return false;
    };
    let Ok(sig) = decode_signature(&tombstone.signature) else {
        return false;
    };
    vk.verify(&dm_tombstone_canonical_bytes(tombstone), &sig)
        .is_ok()
}

fn view_receipt_canonical_bytes(r: &SignedViewReceipt) -> Vec<u8> {
    let payload = CanonicalViewReceiptPayload {
        domain: "hereon.view_receipt.v1",
        post_id: &r.post_id,
        viewer_pubkey: &r.viewer_pubkey,
        viewed_at: r.viewed_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 簽署貼文已讀觸及回執。
pub fn sign_view_receipt(signing_key: &SigningKey, receipt: &SignedViewReceipt) -> String {
    let bytes = view_receipt_canonical_bytes(receipt);
    hex::encode(signing_key.sign(&bytes).to_bytes())
}

/// 驗證貼文已讀觸及回執簽章。
pub fn verify_view_receipt(receipt: &SignedViewReceipt) -> bool {
    let Ok(vk) = verifying_key_from_hex(&receipt.viewer_pubkey) else {
        return false;
    };
    let Ok(sig) = decode_signature(&receipt.signature) else {
        return false;
    };
    vk.verify(&view_receipt_canonical_bytes(receipt), &sig)
        .is_ok()
}

fn reaction_canonical_bytes(r: &Reaction) -> Vec<u8> {
    let payload = CanonicalReactionPayload {
        domain: "hereon.reaction.v1",
        reaction_id: &r.reaction_id,
        post_id: &r.post_id,
        author_pubkey: &r.author_pubkey,
        emoji: &r.emoji,
        active: r.active,
        updated_at: r.updated_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 簽署表情回饋狀態。
pub fn sign_reaction(signing_key: &SigningKey, reaction: &Reaction) -> String {
    let bytes = reaction_canonical_bytes(reaction);
    hex::encode(signing_key.sign(&bytes).to_bytes())
}

/// 驗證表情回饋狀態簽章。
pub fn verify_reaction(reaction: &Reaction) -> bool {
    let Ok(vk) = verifying_key_from_hex(&reaction.author_pubkey) else {
        return false;
    };
    let Ok(sig) = decode_signature(&reaction.signature) else {
        return false;
    };
    let bytes = reaction_canonical_bytes(reaction);
    vk.verify(&bytes, &sig).is_ok()
}

#[derive(Serialize)]
struct CanonicalFriendRequestPayload<'a> {
    domain: &'a str,
    from_pubkey: &'a str,
    from_name: &'a str,
    message: &'a str,
    from_ticket: &'a PeerTicket,
    created_at: i64,
}

#[derive(Serialize)]
struct CanonicalFriendAcceptPayload<'a> {
    domain: &'a str,
    from_pubkey: &'a str,
    from_name: &'a str,
    to_pubkey: &'a str,
    from_ticket: &'a PeerTicket,
    accepted_at: i64,
}

#[derive(Serialize)]
struct CanonicalLanBeaconPayload<'a> {
    domain: &'a str,
    version: u8,
    pubkey: &'a str,
    display_name: &'a str,
    bio: &'a str,
    ticket: &'a PeerTicket,
    ts: i64,
}

fn friend_request_canonical_bytes(req: &SignedFriendRequest) -> Vec<u8> {
    let payload = CanonicalFriendRequestPayload {
        domain: "hereon.friend_request.v1",
        from_pubkey: &req.from_pubkey,
        from_name: &req.from_name,
        message: &req.message,
        from_ticket: &req.from_ticket,
        created_at: req.created_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 簽署點對點好友邀請。
pub fn sign_friend_request(signing_key: &SigningKey, req: &SignedFriendRequest) -> String {
    let bytes = friend_request_canonical_bytes(req);
    hex::encode(signing_key.sign(&bytes).to_bytes())
}

/// 驗證好友邀請 Ed25519 數位簽章，同時確保票券公鑰與發起公鑰一致。
pub fn verify_friend_request(req: &SignedFriendRequest) -> bool {
    if req.from_ticket.pubkey != req.from_pubkey {
        return false;
    }
    let Ok(vk) = verifying_key_from_hex(&req.from_pubkey) else {
        return false;
    };
    let Ok(sig) = decode_signature(&req.signature) else {
        return false;
    };
    let bytes = friend_request_canonical_bytes(req);
    vk.verify(&bytes, &sig).is_ok()
}

fn friend_accept_canonical_bytes(acc: &SignedFriendAccept) -> Vec<u8> {
    let payload = CanonicalFriendAcceptPayload {
        domain: "hereon.friend_accept.v1",
        from_pubkey: &acc.from_pubkey,
        from_name: &acc.from_name,
        to_pubkey: &acc.to_pubkey,
        from_ticket: &acc.from_ticket,
        accepted_at: acc.accepted_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 簽署好友邀請接受確認封包。
pub fn sign_friend_accept(signing_key: &SigningKey, acc: &SignedFriendAccept) -> String {
    let bytes = friend_accept_canonical_bytes(acc);
    hex::encode(signing_key.sign(&bytes).to_bytes())
}

/// 驗證好友接受確認封包簽章。
pub fn verify_friend_accept(acc: &SignedFriendAccept) -> bool {
    if acc.from_ticket.pubkey != acc.from_pubkey {
        return false;
    }
    let Ok(vk) = verifying_key_from_hex(&acc.from_pubkey) else {
        return false;
    };
    let Ok(sig) = decode_signature(&acc.signature) else {
        return false;
    };
    let bytes = friend_accept_canonical_bytes(acc);
    vk.verify(&bytes, &sig).is_ok()
}

fn lan_beacon_canonical_bytes(b: &LanBeacon) -> Vec<u8> {
    let payload = CanonicalLanBeaconPayload {
        domain: "hereon.lan_beacon.v1",
        version: b.version,
        pubkey: &b.pubkey,
        display_name: &b.display_name,
        bio: &b.bio,
        ticket: &b.ticket,
        ts: b.ts,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 簽署區網自動探索廣播封包。
pub fn sign_lan_beacon(signing_key: &SigningKey, beacon: &LanBeacon) -> String {
    let bytes = lan_beacon_canonical_bytes(beacon);
    hex::encode(signing_key.sign(&bytes).to_bytes())
}

/// 驗證區網探索廣播封包簽章與身分一致性。
pub fn verify_lan_beacon(beacon: &LanBeacon) -> bool {
    if beacon.ticket.pubkey != beacon.pubkey {
        return false;
    }
    let Ok(vk) = verifying_key_from_hex(&beacon.pubkey) else {
        return false;
    };
    let Ok(sig) = decode_signature(&beacon.signature) else {
        return false;
    };
    let bytes = lan_beacon_canonical_bytes(beacon);
    vk.verify(&bytes, &sig).is_ok()
}

#[derive(Serialize)]
struct CanonicalDirectMessagePayload<'a> {
    domain: &'a str,
    msg_id: &'a str,
    sender_pubkey: &'a str,
    recipient_pubkey: &'a str,
    content_text: &'a str,
    links: &'a [LinkItem],
    media_hashes: Vec<(&'a str, &'a str)>,
    created_at: i64,
}

fn direct_message_canonical_bytes(dm: &DirectMessage) -> Vec<u8> {
    let payload = CanonicalDirectMessagePayload {
        domain: "hereon.dm.v1",
        msg_id: &dm.msg_id,
        sender_pubkey: &dm.sender_pubkey,
        recipient_pubkey: &dm.recipient_pubkey,
        content_text: &dm.content_text,
        links: &dm.links,
        media_hashes: dm
            .media
            .iter()
            .map(|m| (m.media_id.as_str(), m.file_hash.as_str()))
            .collect(),
        created_at: dm.created_at,
    };
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// 簽署一對一加密私訊內容與附件清單。
pub fn sign_direct_message(signing_key: &SigningKey, dm: &DirectMessage) -> String {
    let bytes = direct_message_canonical_bytes(dm);
    hex::encode(signing_key.sign(&bytes).to_bytes())
}

/// 驗證私訊 Ed25519 數位簽章。
pub fn verify_direct_message(dm: &DirectMessage) -> bool {
    let Ok(vk) = verifying_key_from_hex(&dm.sender_pubkey) else {
        return false;
    };
    let Ok(sig) = decode_signature(&dm.signature) else {
        return false;
    };
    let bytes = direct_message_canonical_bytes(dm);
    vk.verify(&bytes, &sig).is_ok()
}

fn decode_signature(sig_hex: &str) -> Result<Signature> {
    let raw = hex::decode(sig_hex.trim())
        .map_err(|e| HereonError::Crypto(format!("簽章 Hex 解碼失敗：{e}")))?;
    let arr: [u8; 64] = raw
        .try_into()
        .map_err(|_| HereonError::Crypto("簽章長度必須為 64 位元組".to_string()))?;
    Ok(Signature::from_bytes(&arr))
}
