//! `hereon-core`：Hereon 完全無伺服器去中心化社群平台之純 Rust 核心函式庫。
//!
//! 本模組將本機 SQLite/FTS5 儲存、Ed25519/Argon2id 密碼學驗證、`iroh` P2P 通訊、
//! 記憶體嚴格即用即毀模型與純時間軸組合引擎完全與介面解耦，
//! 方便未來擴充至任何桌面或行動端原生 FFI 應用。

pub mod crypto;
pub mod db;
pub mod discovery;
pub mod error;
pub mod feed;
pub mod models;
pub mod p2p;
pub mod recommender;

pub use db::LocalStore;
pub use discovery::LanDiscovery;
pub use error::{HereonError, Result};
pub use feed::{
    EphemeralStore, build_chronological_feed, search_filtered_feed, search_unified_feed,
};
pub use models::*;
pub use p2p::{HEREON_ALPN, NodeEvent, P2pNode};
pub use recommender::{build_recommended_feed, extract_keywords, get_recommender_profile};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{pubkey_hex, verify_comment, verify_comment_tombstone, verify_post};
    use std::sync::Arc;
    use tempfile::TempDir;
    use tokio::sync::{RwLock, broadcast};
    use tokio::time::{Duration, sleep};

    #[test]
    fn test_identity_encryption_and_wrong_password() {
        let dir = TempDir::new().unwrap();
        let store = LocalStore::open(dir.path()).unwrap();
        assert!(!store.has_identity().unwrap());

        let (info, sk) = store.init_identity("小樹", "secret-pass-2026").unwrap();
        assert!(store.has_identity().unwrap());
        assert_eq!(info.pubkey, pubkey_hex(&sk));

        let wrong = store.unlock_identity("wrong-password");
        assert!(matches!(wrong, Err(HereonError::Auth(_))));

        let (unlocked_info, unlocked_sk) = store.unlock_identity("secret-pass-2026").unwrap();
        assert_eq!(unlocked_info.pubkey, info.pubkey);
        assert_eq!(unlocked_sk.to_bytes(), sk.to_bytes());
    }

    #[test]
    fn test_post_signature_and_tamper_detection() {
        let dir = TempDir::new().unwrap();
        let store = LocalStore::open(dir.path()).unwrap();
        let (_, sk) = store.init_identity("小樹", "pw123456").unwrap();

        let media = store
            .save_local_media("pending", "photo.jpg", "image/jpeg", b"fake-jpeg-data")
            .unwrap();
        let mut post = store
            .create_local_post(
                &sk,
                "小樹",
                None,
                "今天在花蓮看海，無演算法真清靜！",
                vec![LinkItem {
                    url: "https://example.org/hereon".to_string(),
                    title: "Hereon 架構說明".to_string(),
                    description: None,
                }],
                vec![media],
            )
            .unwrap();

        assert!(verify_post(&post));

        // 竄改文字應立即驗簽失敗
        let mut tampered_text = post.clone();
        tampered_text.content_text.push_str("（遭竄改）");
        assert!(!verify_post(&tampered_text));

        // 竄改多媒體雜湊亦應驗簽失敗（修補原報告草案漏洞）
        post.media[0].file_hash =
            "0000000000000000000000000000000000000000000000000000000000000000".to_string();
        assert!(!verify_post(&post));
    }

    #[test]
    fn test_fts5_traditional_chinese_search() {
        let dir = TempDir::new().unwrap();
        let store = LocalStore::open(dir.path()).unwrap();
        let (_, sk) = store.init_identity("測試者", "pw123456").unwrap();

        store
            .create_local_post(
                &sk,
                "測試者",
                None,
                "去中心化社群平台測試：台灣山海風景紀錄",
                vec![],
                vec![],
            )
            .unwrap();
        store
            .create_local_post(
                &sk,
                "測試者",
                None,
                "另一篇關於咖啡烘焙筆記",
                vec![],
                vec![],
            )
            .unwrap();

        // 3 字以上走 FTS5 trigram
        let hits3 = store.search_persisted_posts("去中心化", false, 20).unwrap();
        assert_eq!(hits3.len(), 1);
        assert!(hits3[0].content_text.contains("台灣山海"));

        // 1–2 字走 LIKE fallback
        let hits2 = store.search_persisted_posts("咖啡", false, 20).unwrap();
        assert_eq!(hits2.len(), 1);
        assert!(hits2[0].content_text.contains("烘焙"));
    }

    #[test]
    fn test_circles_and_transparent_filter_rules() {
        let dir = TempDir::new().unwrap();
        let store = LocalStore::open(dir.path()).unwrap();
        let (me, _) = store.init_identity("我", "pw123456").unwrap();
        let mut settings = store.get_settings().unwrap();
        settings.cache_peer_posts = true;
        store.update_settings(&settings).unwrap();

        // 建立兩位好友的隨機金鑰
        let sk_a = crypto::signing_key_from_bytes(&crypto::generate_secret_bytes().unwrap());
        let pk_a = pubkey_hex(&sk_a);
        let sk_b = crypto::signing_key_from_bytes(&crypto::generate_secret_bytes().unwrap());
        let pk_b = pubkey_hex(&sk_b);

        // 好友 A 在「摯友」與「同好」兩個分圈，允許存取
        store
            .upsert_peer(
                &pk_a,
                "阿明",
                &["摯友".to_string(), "同好".to_string()],
                true,
                None,
            )
            .unwrap();
        // 好友 B 被封鎖（is_allowed = false）
        store
            .upsert_peer(&pk_b, "廣告帳號", &["預設".to_string()], false, None)
            .unwrap();

        let dir_a = TempDir::new().unwrap();
        let store_a = LocalStore::open(dir_a.path()).unwrap();
        let mut p_a1 = store_a
            .create_local_post(&sk_a, "阿明", None, "週末一起去爬玉山！", vec![], vec![])
            .unwrap();
        p_a1.created_at = 1000;
        p_a1.signature = crypto::sign_post(&sk_a, &p_a1);

        let mut p_a2 = store_a
            .create_local_post(
                &sk_a,
                "阿明",
                None,
                "這則含有劇透關鍵字請靜音",
                vec![],
                vec![],
            )
            .unwrap();
        p_a2.created_at = 2000;
        p_a2.signature = crypto::sign_post(&sk_a, &p_a2);

        let dir_b = TempDir::new().unwrap();
        let store_b = LocalStore::open(dir_b.path()).unwrap();
        let p_b = store_b
            .create_local_post(&sk_b, "廣告", None, "不該看到的封鎖貼文", vec![], vec![])
            .unwrap();

        store.upsert_cached_peer_post(&p_a1).unwrap();
        store.upsert_cached_peer_post(&p_a2).unwrap();
        store.upsert_cached_peer_post(&p_b).unwrap();

        store.add_filter_rule("mute_keyword", "劇透").unwrap();

        let eph = EphemeralStore::new();
        // 套用規則時：封鎖好友 B 被過濾，含「劇透」的 p_a2 被規則隱藏並透明計數 = 1
        let feed = build_chronological_feed(
            &store,
            &eph,
            &me.pubkey,
            &FeedQueryOptions {
                circle: Some("同好".to_string()),
                include_self: false,
                bypass_rules: false,
                limit: 50,
                author_pubkey: None,
            },
        )
        .unwrap();
        assert_eq!(feed.items.len(), 1);
        assert_eq!(feed.items[0].post.post_id, p_a1.post_id);
        assert_eq!(feed.filtered_out_count, 1);

        // 一鍵停用規則後，兩則都按時間軸由新到舊出現（p_a2 -> p_a1）
        let feed_raw = build_chronological_feed(
            &store,
            &eph,
            &me.pubkey,
            &FeedQueryOptions {
                circle: None,
                include_self: true,
                bypass_rules: true,
                limit: 50,
                author_pubkey: None,
            },
        )
        .unwrap();
        assert_eq!(feed_raw.items.len(), 2);
        assert_eq!(feed_raw.items[0].post.post_id, p_a2.post_id);
        assert_eq!(feed_raw.items[1].post.post_id, p_a1.post_id);
    }

    #[test]
    fn test_encrypted_backup_export_and_restore() {
        let src_dir = TempDir::new().unwrap();
        let store = LocalStore::open(src_dir.path()).unwrap();
        let (info, sk) = store.init_identity("備份測試者", "login-pw").unwrap();
        let media = store
            .save_local_media("p1", "pic.png", "image/png", b"png-binary-content")
            .unwrap();
        let post = store
            .create_local_post(
                &sk,
                "備份測試者",
                None,
                "備份保留貼文內容",
                vec![],
                vec![media.clone()],
            )
            .unwrap();

        let backup_blob = store.export_encrypted_backup("backup-pw-999").unwrap();

        let dst_dir = TempDir::new().unwrap();
        let wrong = LocalStore::restore_encrypted_backup(&backup_blob, "bad-pw", dst_dir.path());
        assert!(matches!(wrong, Err(HereonError::Auth(_))));

        LocalStore::restore_encrypted_backup(&backup_blob, "backup-pw-999", dst_dir.path())
            .unwrap();

        let restored = LocalStore::open(dst_dir.path()).unwrap();
        let restored_id = restored.get_identity_info().unwrap().unwrap();
        assert_eq!(restored_id.pubkey, info.pubkey);
        let posts = restored.list_persisted_posts(false, 20).unwrap();
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].post_id, post.post_id);
        let (_, path) = restored.find_media_file(&media.media_id).unwrap().unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"png-binary-content");
    }

    #[tokio::test]
    async fn test_real_iroh_p2p_sync_ephemeral_and_tombstone() {
        let dir_a = TempDir::new().unwrap();
        let dir_b = TempDir::new().unwrap();
        let store_a = Arc::new(LocalStore::open(dir_a.path()).unwrap());
        let store_b = Arc::new(LocalStore::open(dir_b.path()).unwrap());

        let (id_a, sk_a) = store_a.init_identity("節點甲", "pass-a").unwrap();
        let (id_b, sk_b) = store_b.init_identity("節點乙", "pass-b").unwrap();

        let eph_a = Arc::new(RwLock::new(EphemeralStore::new()));
        let eph_b = Arc::new(RwLock::new(EphemeralStore::new()));
        let (tx_a, _) = broadcast::channel(64);
        let (tx_b, _) = broadcast::channel(64);

        // 本機雙節點實測採用 direct_only = true（使用 Loopback QUIC 直連，不依賴外部網路）
        let node_a = P2pNode::start_with_options(
            Arc::clone(&store_a),
            Arc::clone(&eph_a),
            &sk_a,
            true,
            false,
            tx_a,
        )
        .await
        .unwrap();
        let node_b = P2pNode::start_with_options(
            Arc::clone(&store_b),
            Arc::clone(&eph_b),
            &sk_b,
            true,
            false,
            tx_b,
        )
        .await
        .unwrap();

        let ticket_a = node_a.my_ticket().unwrap();
        let ticket_b = node_b.my_ticket().unwrap();

        // 雙方互加白名單
        store_a
            .upsert_peer(
                &id_b.pubkey,
                "乙友",
                &["摯友".to_string()],
                true,
                Some(&serde_json::to_string(&ticket_b).unwrap()),
            )
            .unwrap();
        store_b
            .upsert_peer(
                &id_a.pubkey,
                "甲友",
                &["摯友".to_string()],
                true,
                Some(&serde_json::to_string(&ticket_a).unwrap()),
            )
            .unwrap();

        // 節點甲發佈含圖片附件的貼文
        let img_bytes = b"real-iroh-image-payload-123456";
        let media = store_a
            .save_local_media("pending", "sea.png", "image/png", img_bytes)
            .unwrap();
        let post_a = store_a
            .create_local_post(
                &sk_a,
                "節點甲",
                None,
                "來自 iroh 直連的真實貼文",
                vec![],
                vec![media.clone()],
            )
            .unwrap();

        // 節點乙主動撥號同步節點甲
        let status_on_b = node_b.connect_and_sync_peer(&id_a.pubkey).await.unwrap();
        assert!(status_on_b.online);

        // 驗證節點乙在嚴格即時模式下，已於記憶體收到貼文與通過 SHA-256 校驗的圖片
        {
            let eph_read = eph_b.read().await;
            let feed_b = build_chronological_feed(
                &store_b,
                &eph_read,
                &id_b.pubkey,
                &FeedQueryOptions {
                    circle: None,
                    include_self: true,
                    bypass_rules: false,
                    limit: 20,
                    author_pubkey: None,
                },
            )
            .unwrap();
            assert_eq!(feed_b.items.len(), 1);
            assert_eq!(feed_b.items[0].post.post_id, post_a.post_id);
            assert!(feed_b.items[0].verified);

            let (mime, got_bytes) = eph_read.get_media_bytes(&media.media_id).unwrap();
            assert_eq!(mime, "image/png");
            assert_eq!(got_bytes, img_bytes);
        }
        // 嚴格模式下不應寫入乙方的 SQLite
        assert_eq!(store_b.list_persisted_posts(true, 20).unwrap().len(), 0);

        // 乙對甲的貼文留言並即時推送
        let c_b = store_b
            .create_local_comment(&sk_b, "節點乙", &post_a.post_id, "收到！畫面超流暢")
            .unwrap();
        node_b.broadcast_comment(&c_b).await;
        sleep(Duration::from_millis(250)).await;
        assert_eq!(
            store_a
                .list_persisted_comments_grouped()
                .unwrap()
                .get(&post_a.post_id)
                .map(|v| v.len()),
            Some(1)
        );

        // 測試嚴格即時模式「離線即抹除」：關閉甲節點 -> 乙端應自動清空甲之記憶體動態
        node_a.shutdown().await;
        for _ in 0..20 {
            if !eph_b.read().await.peer_status(&id_a.pubkey).online {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
        let status_after = eph_b.read().await.peer_status(&id_a.pubkey);
        assert!(!status_after.online);
        assert_eq!(status_after.ephemeral_post_count, 0);
        assert!(
            eph_b
                .read()
                .await
                .get_media_bytes(&media.media_id)
                .is_none()
        );

        // 測試簽章刪文墓碑（在快取模式下確保甲刪文後，乙也會抹除）
        let mut settings_b = store_b.get_settings().unwrap();
        settings_b.strict_ephemeral_mode = false;
        settings_b.cache_peer_posts = true;
        store_b.update_settings(&settings_b).unwrap();

        let node_a2 = P2pNode::start_with_options(
            Arc::clone(&store_a),
            Arc::clone(&eph_a),
            &sk_a,
            true,
            false,
            broadcast::channel(16).0,
        )
        .await
        .unwrap();
        let ticket_a2 = node_a2.my_ticket().unwrap();
        store_b
            .upsert_peer(
                &id_a.pubkey,
                "甲友",
                &["摯友".to_string()],
                true,
                Some(&serde_json::to_string(&ticket_a2).unwrap()),
            )
            .unwrap();
        node_b.connect_and_sync_peer(&id_a.pubkey).await.unwrap();
        assert_eq!(store_b.list_persisted_posts(true, 20).unwrap().len(), 1);

        // 甲刪除該貼文並廣播 Tombstone
        let tombstone = store_a
            .delete_local_post_with_tombstone(&sk_a, &post_a.post_id)
            .unwrap();
        node_a2.broadcast_tombstone(&tombstone).await;
        sleep(Duration::from_millis(300)).await;
        assert_eq!(store_b.list_persisted_posts(true, 20).unwrap().len(), 0);

        node_a2.shutdown().await;
        node_b.shutdown().await;
    }

    #[tokio::test]
    async fn test_facebook_style_friend_request_and_lan_discovery() {
        let dir_a = TempDir::new().unwrap();
        let dir_b = TempDir::new().unwrap();
        let store_a = Arc::new(LocalStore::open(dir_a.path()).unwrap());
        let store_b = Arc::new(LocalStore::open(dir_b.path()).unwrap());

        let (id_a, sk_a) = store_a.init_identity("甲主動方", "pw-a").unwrap();
        let (id_b, sk_b) = store_b.init_identity("乙確認方", "pw-b").unwrap();

        // 乙預先發佈一則私密動態
        let post_b = store_b
            .create_local_post(
                &sk_b,
                "乙確認方",
                None,
                "只有成為好友才看得到",
                vec![],
                vec![],
            )
            .unwrap();

        let eph_a = Arc::new(RwLock::new(EphemeralStore::new()));
        let eph_b = Arc::new(RwLock::new(EphemeralStore::new()));
        let (tx_a, _) = broadcast::channel(64);
        let (tx_b, _) = broadcast::channel(64);

        let node_a = P2pNode::start(Arc::clone(&store_a), Arc::clone(&eph_a), &sk_a, true, tx_a)
            .await
            .unwrap();
        let node_b = P2pNode::start(Arc::clone(&store_b), Arc::clone(&eph_b), &sk_b, true, tx_b)
            .await
            .unwrap();

        // 1. 驗證區網 UDP 自動探索互相發現
        let mut found_b = None;
        for _ in 0..25 {
            let list = node_a.list_discovered_peers().await;
            if let Some(hit) = list.into_iter().find(|d| d.pubkey == id_b.pubkey) {
                found_b = Some(hit);
                break;
            }
            sleep(Duration::from_millis(250)).await;
        }
        let discovered_b = found_b.expect("甲應能透過區網探索發現乙");
        assert_eq!(discovered_b.display_name, "乙確認方");

        // 2. 甲主動送出類 FB 好友邀請
        let delivery = node_a
            .send_friend_request(
                &discovered_b.ticket,
                None,
                &["摯友".to_string()],
                "嗨！加個好友",
            )
            .await
            .unwrap();
        assert_eq!(delivery, FriendRequestDelivery::Delivered);

        let peer_on_a = store_a.get_peer(&id_b.pubkey).unwrap().unwrap();
        assert_eq!(peer_on_a.relationship, RelationshipStatus::OutgoingPending);

        let peer_on_b = store_b.get_peer(&id_a.pubkey).unwrap().unwrap();
        assert_eq!(peer_on_b.relationship, RelationshipStatus::IncomingPending);
        assert_eq!(peer_on_b.request_message, "嗨！加個好友");

        // 3. 確認未核准前甲無法同步乙的貼文
        assert!(node_a.connect_and_sync_peer(&id_b.pubkey).await.is_err());

        // 4. 乙點選「確認接受」邀請，雙方應自動升級為正式好友並立即在線同步動態
        let st_on_b = node_b
            .accept_friend_request(&id_a.pubkey, Some("甲同學"), Some(&["同好".to_string()]))
            .await
            .unwrap();
        assert!(st_on_b.online);

        let mut accepted_on_a = false;
        for _ in 0..20 {
            if let Ok(Some(p)) = store_a.get_peer(&id_b.pubkey)
                && p.relationship == RelationshipStatus::Accepted
            {
                accepted_on_a = true;
                break;
            }
            sleep(Duration::from_millis(150)).await;
        }
        assert!(accepted_on_a, "甲應自動收到乙的接受確認而升級為正式好友");

        // 等待甲同步完乙的貼文
        let mut saw_post_b = false;
        for _ in 0..20 {
            let eph_read = eph_a.read().await;
            let feed_a = build_chronological_feed(
                &store_a,
                &eph_read,
                &id_a.pubkey,
                &FeedQueryOptions {
                    circle: None,
                    include_self: true,
                    bypass_rules: false,
                    limit: 20,
                    author_pubkey: None,
                },
            )
            .unwrap();
            if feed_a
                .items
                .iter()
                .any(|i| i.post.post_id == post_b.post_id)
            {
                saw_post_b = true;
                break;
            }
            drop(eph_read);
            sleep(Duration::from_millis(150)).await;
        }
        assert!(saw_post_b, "互加完成後甲應能自動看到乙的動態");

        // 5. 測試封鎖後拒收邀請
        store_b.block_peer(&id_a.pubkey, None).unwrap();
        let blocked_res = store_b.upsert_incoming_friend_request(&SignedFriendRequest {
            from_pubkey: id_a.pubkey.clone(),
            from_name: "甲".to_string(),
            message: "再試一次".to_string(),
            from_ticket: node_a.my_ticket().unwrap(),
            created_at: 123,
            signature: "00".repeat(64),
        });
        assert!(blocked_res.is_err());

        node_a.shutdown().await;
        node_b.shutdown().await;
    }

    #[test]
    fn test_whitebox_recommender_and_learning_signals() {
        let dir = tempfile::tempdir().unwrap();
        let store = LocalStore::open(dir.path()).unwrap();
        let (id, sk) = store.init_identity("推薦測試者", "pass-rec-123").unwrap();

        let post_photo = store
            .create_local_post_with_visibility(
                &sk,
                &id.display_name,
                None,
                "今天在陽明山拍了許多銀河照片 #攝影 #天文",
                vec![],
                vec![],
                "public",
            )
            .unwrap();
        let post_other = store
            .create_local_post_with_visibility(
                &sk,
                &id.display_name,
                None,
                "剛剛喝了一杯美式咖啡",
                vec![],
                vec![],
                "friends",
            )
            .unwrap();

        // 加入手動興趣關鍵字「攝影」與本機互動學習訊號
        store.upsert_user_interest("攝影", 2.5, "manual").unwrap();
        store
            .record_interaction_event(&InteractionSignal {
                post_id: post_photo.post_id.clone(),
                author_pubkey: id.pubkey.clone(),
                event_type: "video_play".to_string(),
                media_type: "video".to_string(),
                dwell_ms: 4200,
                keywords: vec!["攝影".to_string()],
            })
            .unwrap();

        let eph = EphemeralStore::default();
        let rec_feed = build_recommended_feed(
            &store,
            &eph,
            &id.pubkey,
            &FeedQueryOptions {
                circle: None,
                include_self: true,
                bypass_rules: false,
                limit: 20,
                author_pubkey: None,
            },
        )
        .unwrap();

        assert_eq!(rec_feed.items.len(), 2);
        assert_eq!(
            rec_feed.items[0].post.post_id, post_photo.post_id,
            "符合興趣關鍵字的貼文應排在為你推薦第一位"
        );
        assert!(
            !rec_feed.items[0].recommendation_reasons.is_empty(),
            "為你推薦應附帶透明推薦理由標籤"
        );
        assert!(
            rec_feed.items[0]
                .recommendation_reason_items
                .iter()
                .any(|r| r.code == "manual_interest" && r.param.as_deref() == Some("攝影")),
            "為你推薦應同時附帶結構化理由供多國語言渲染"
        );
        let kws_ja = extract_keywords("東京でカメラとコーヒーを楽しむ", &[], &[]);
        assert!(kws_ja.iter().any(|k| k == "カメラ"));
        assert!(kws_ja.iter().any(|k| k == "コーヒー"));
        let score_before = rec_feed.items[0].recommendation_score.unwrap_or(0.0);

        // 點選「減少推薦」應降低該貼文推薦分數
        store
            .record_interaction_event(&InteractionSignal {
                post_id: post_photo.post_id.clone(),
                author_pubkey: id.pubkey.clone(),
                event_type: "not_interested".to_string(),
                media_type: "text".to_string(),
                dwell_ms: 0,
                keywords: vec![],
            })
            .unwrap();
        let rec_after_dislike = build_recommended_feed(
            &store,
            &eph,
            &id.pubkey,
            &FeedQueryOptions {
                circle: None,
                include_self: true,
                bypass_rules: false,
                limit: 20,
                author_pubkey: None,
            },
        )
        .unwrap();
        let disliked_item = rec_after_dislike
            .items
            .iter()
            .find(|i| i.post.post_id == post_photo.post_id)
            .unwrap();
        assert!(
            disliked_item.recommendation_score.unwrap_or(0.0) < score_before,
            "送出減少推薦訊號後分數應下降"
        );
        assert!(
            rec_after_dislike
                .items
                .iter()
                .any(|i| i.post.post_id == post_other.post_id)
        );

        // 清空學習紀錄後，手動興趣關鍵字（manual）應保持完整保留
        store.clear_learning_history().unwrap();
        let profile = get_recommender_profile(&store).unwrap();
        assert_eq!(profile.total_signals, 0);
        assert!(
            profile
                .interests
                .iter()
                .any(|i| i.keyword == "攝影" && i.source == "manual"),
            "清空學習紀錄不應刪除使用者手動設定的興趣關鍵字"
        );
    }

    #[tokio::test]
    async fn test_cross_network_friend_suggestions_and_mutual_count() {
        // 1. 單元驗證 EphemeralStore 彙整共同好友與過濾已認識對象
        let dir = TempDir::new().unwrap();
        let store = LocalStore::open(dir.path()).unwrap();
        let (id_a_unit, _) = store.init_identity("甲", "pass-a-123").unwrap();

        let pk_b = "b".repeat(64);
        let pk_c = "c".repeat(64);
        let ticket_b = PeerTicket {
            version: 1,
            pubkey: pk_b.clone(),
            display_name: "朋友乙".to_string(),
            relay_url: None,
            direct_addrs: vec![],
        };
        let ticket_c = PeerTicket {
            version: 1,
            pubkey: pk_c.clone(),
            display_name: "朋友丙".to_string(),
            relay_url: None,
            direct_addrs: vec![],
        };

        let ticket_b_json = serde_json::to_string(&ticket_b).unwrap();
        store
            .upsert_peer(
                &pk_b,
                "乙暱稱",
                &["摯友".to_string()],
                true,
                Some(&ticket_b_json),
            )
            .unwrap();

        let mut eph = EphemeralStore::new();
        eph.insert_friend_suggestions(
            &pk_b,
            vec![FriendSuggestionItem {
                pubkey: pk_c.clone(),
                display_name: "朋友丙".to_string(),
                bio: "喜歡戶外露營".to_string(),
                ticket_encoded: ticket_c.encode_ticket().unwrap(),
            }],
        );

        let peers = store.list_peers().unwrap();
        let suggestions = eph.list_friend_suggestions(&id_a_unit.pubkey, &peers);
        assert_eq!(suggestions.len(), 1);
        assert_eq!(suggestions[0].pubkey, pk_c);
        assert_eq!(suggestions[0].display_name, "朋友丙");
        assert_eq!(suggestions[0].mutual_count, 1);
        assert_eq!(suggestions[0].mutual_friends, vec!["乙暱稱".to_string()]);

        // 2. 真實雙節點 QUIC P2P 同步驗證 SyncResponse.friend_suggestions 傳遞
        let dir_a = TempDir::new().unwrap();
        let dir_b = TempDir::new().unwrap();
        let store_a = Arc::new(LocalStore::open(dir_a.path()).unwrap());
        let store_b = Arc::new(LocalStore::open(dir_b.path()).unwrap());
        let (id_a, sk_a) = store_a.init_identity("節點甲", "pass-node-a").unwrap();
        let (id_b, sk_b) = store_b.init_identity("節點乙", "pass-node-b").unwrap();

        let eph_a = Arc::new(RwLock::new(EphemeralStore::new()));
        let eph_b = Arc::new(RwLock::new(EphemeralStore::new()));
        let (tx_a, _) = broadcast::channel(32);
        let (tx_b, _) = broadcast::channel(32);

        let node_a = P2pNode::start_with_options(
            Arc::clone(&store_a),
            Arc::clone(&eph_a),
            &sk_a,
            true,
            false,
            tx_a,
        )
        .await
        .unwrap();
        let node_b = P2pNode::start_with_options(
            Arc::clone(&store_b),
            Arc::clone(&eph_b),
            &sk_b,
            true,
            false,
            tx_b,
        )
        .await
        .unwrap();

        let ta_json = serde_json::to_string(&node_a.my_ticket().unwrap()).unwrap();
        let tb_json = serde_json::to_string(&node_b.my_ticket().unwrap()).unwrap();
        let tc_json = serde_json::to_string(&ticket_c).unwrap();

        store_a
            .upsert_peer(
                &id_b.pubkey,
                "朋友乙",
                &["摯友".to_string()],
                true,
                Some(&tb_json),
            )
            .unwrap();
        store_b
            .upsert_peer(
                &id_a.pubkey,
                "節點甲",
                &["摯友".to_string()],
                true,
                Some(&ta_json),
            )
            .unwrap();
        // 乙的好友丙
        store_b
            .upsert_peer(&pk_c, "朋友丙", &["同好".to_string()], true, Some(&tc_json))
            .unwrap();

        node_a.connect_and_sync_peer(&id_b.pubkey).await.unwrap();

        let peers_a = store_a.list_peers().unwrap();
        let live_suggestions = eph_a
            .read()
            .await
            .list_friend_suggestions(&id_a.pubkey, &peers_a);
        assert_eq!(live_suggestions.len(), 1);
        assert_eq!(live_suggestions[0].pubkey, pk_c);
        assert_eq!(
            live_suggestions[0].mutual_friends,
            vec!["朋友乙".to_string()]
        );
        assert_eq!(live_suggestions[0].mutual_count, 1);

        node_a.shutdown().await;
        node_b.shutdown().await;
    }

    #[test]
    fn test_single_reaction_auto_links_editing_and_reach() {
        let dir = TempDir::new().unwrap();
        let store = LocalStore::open(dir.path()).unwrap();
        let (id_a, sk_a) = store.init_identity("小樹", "pass-edit-1").unwrap();
        let (id_other, sk_other) = {
            let dir2 = TempDir::new().unwrap();
            let st2 = LocalStore::open(dir2.path()).unwrap();
            st2.init_identity("阿明", "pass-edit-2").unwrap()
        };

        // 1. 自動擷取內文超連結（貼文本身就支援超連結）
        let post = store
            .create_local_post_with_visibility(
                &sk_a,
                &id_a.display_name,
                None,
                "推薦大家看這篇遊記：https://example.org/travel-notes，風景超棒！",
                vec![],
                vec![],
                "friends",
            )
            .unwrap();
        assert_eq!(post.links.len(), 1);
        assert_eq!(post.links[0].url, "https://example.org/travel-notes");
        assert!(verify_post(&post));

        // 2. 本人編輯貼文（updated_at 遞增、連結更新、重簽驗簽通過），他人無權編輯
        let edited = store
            .edit_local_post(
                &sk_a,
                &post.post_id,
                "更新網址看這裡 https://hereon.app/demo #旅遊",
                Some("public"),
            )
            .unwrap();
        assert!(edited.updated_at > 0);
        assert_eq!(edited.visibility, "public");
        assert_eq!(edited.links.len(), 1);
        assert_eq!(edited.links[0].url, "https://hereon.app/demo");
        assert!(verify_post(&edited));
        assert!(
            store
                .edit_local_post(&sk_other, &post.post_id, "惡意偷改", None)
                .is_err()
        );

        // 3. 同一人對同一貼文只能保留一種心情圖示
        store
            .toggle_local_reaction(&sk_a, &post.post_id, "👍")
            .unwrap();
        store
            .toggle_local_reaction(&sk_a, &post.post_id, "❤️")
            .unwrap();
        let rx_map = store.list_persisted_reactions_grouped().unwrap();
        let active_emojis: Vec<&str> = rx_map[&post.post_id]
            .iter()
            .filter(|r| r.active)
            .map(|r| r.emoji.as_str())
            .collect();
        assert_eq!(active_emojis, vec!["❤️"], "切換心情後應僅保留最後一種");

        // 再次點相同 emoji 則取消收回
        store
            .toggle_local_reaction(&sk_a, &post.post_id, "❤️")
            .unwrap();
        let rx_map2 = store.list_persisted_reactions_grouped().unwrap();
        assert!(rx_map2[&post.post_id].iter().all(|r| !r.active));

        // 4. 富媒體留言（圖片附件 + 自動超連結 + 留言心情 + 編輯 + 刪除墓碑）
        let c_media = store
            .save_comment_media("pending", "note.jpg", "image/jpeg", b"comment-jpeg-bytes")
            .unwrap();
        let comment = store
            .create_local_comment_rich(
                &sk_a,
                &id_a.display_name,
                &post.post_id,
                "我也在這裡拍了照片 https://example.org/pic",
                vec![],
                vec![c_media.clone()],
            )
            .unwrap();
        assert_eq!(comment.links.len(), 1);
        assert_eq!(comment.media.len(), 1);
        assert!(verify_comment(&comment));
        assert!(
            store
                .find_local_own_media_file(&c_media.media_id)
                .unwrap()
                .is_some()
        );

        // 留言單人單一心情
        let c_target = format!("comment:{}", comment.comment_id);
        store.toggle_local_reaction(&sk_a, &c_target, "😂").unwrap();
        store.toggle_local_reaction(&sk_a, &c_target, "🔥").unwrap();
        let crx = store.list_persisted_reactions_grouped().unwrap();
        let active_c_emojis: Vec<&str> = crx[&c_target]
            .iter()
            .filter(|r| r.active)
            .map(|r| r.emoji.as_str())
            .collect();
        assert_eq!(active_c_emojis, vec!["🔥"]);

        // 留言編輯（非本人拒絕、本人允許）
        assert!(
            store
                .edit_local_comment(&sk_other, &comment.comment_id, "不能改別人留言")
                .is_err()
        );
        let edited_c = store
            .edit_local_comment(
                &sk_a,
                &comment.comment_id,
                "修正照片連結 https://hereon.app/ok",
            )
            .unwrap();
        assert!(edited_c.updated_at > 0);
        assert_eq!(edited_c.links[0].url, "https://hereon.app/ok");
        assert!(verify_comment(&edited_c));

        // 5. 貼文觸及人數（不計入作者本人，去重計算多位不同觀看者）
        store
            .record_post_reach(&post.post_id, &id_a.pubkey)
            .unwrap();
        store
            .record_post_reach(&post.post_id, &id_other.pubkey)
            .unwrap();
        store
            .record_post_reach(&post.post_id, &id_other.pubkey)
            .unwrap();
        let pk_third = "d".repeat(64);
        store.record_post_reach(&post.post_id, &pk_third).unwrap();
        let reach_map = store.list_own_post_reach_counts(&id_a.pubkey).unwrap();
        assert_eq!(reach_map.get(&post.post_id), Some(&2));

        // 6. 本人刪除留言與墓碑
        assert!(
            store
                .delete_local_comment_with_tombstone(&sk_other, &comment.comment_id)
                .is_err()
        );
        let tomb = store
            .delete_local_comment_with_tombstone(&sk_a, &comment.comment_id)
            .unwrap();
        assert!(verify_comment_tombstone(&tomb));
        assert!(store.is_comment_tombstoned(&comment.comment_id).unwrap());
    }

    #[test]
    fn test_profile_visibility_and_friend_author_feed() {
        let dir = TempDir::new().unwrap();
        let store = LocalStore::open(dir.path()).unwrap();
        let (me, _sk_me) = store.init_identity("小華", "pw-1234").unwrap();

        // 設定個人資料，部分欄位設為對好友隱藏
        let profile = ProfileDetails {
            bio: ProfileField {
                value: "喜歡登山與咖啡".to_string(),
                visible: true,
            },
            location: ProfileField {
                value: "台北市大安區".to_string(),
                visible: false,
            },
            birthday: ProfileField {
                value: "1995-05-20".to_string(),
                visible: false,
            },
            occupation: ProfileField {
                value: "設計師".to_string(),
                visible: true,
            },
            interests: ProfileField {
                value: "攝影、手沖咖啡".to_string(),
                visible: true,
            },
            website: ProfileField {
                value: "https://example.org".to_string(),
                visible: true,
            },
            contact: ProfileField {
                value: "0912-345-678".to_string(),
                visible: false,
            },
            avatar_media_id: None,
            cover_media_id: None,
        };
        let updated = store.update_profile_details("小華", &profile).unwrap();
        assert_eq!(updated.profile.location.value, "台北市大安區");
        assert_eq!(updated.profile.occupation.value, "設計師");

        // 傳給好友的版本必須徹底抹除隱藏項目內容
        let shared = updated.profile.sanitized_for_friends();
        assert_eq!(shared.bio.value, "喜歡登山與咖啡");
        assert_eq!(shared.occupation.value, "設計師");
        assert!(shared.location.value.is_empty());
        assert!(!shared.location.visible);
        assert!(shared.birthday.value.is_empty());
        assert!(shared.contact.value.is_empty());

        // 建立好友 A 與好友 B，並驗證寫入好友公開資料與指定作者貼文過濾
        let sk_a = ed25519_dalek::SigningKey::from_bytes(&[11u8; 32]);
        let pk_a = pubkey_hex(&sk_a);
        let sk_b = ed25519_dalek::SigningKey::from_bytes(&[12u8; 32]);
        let pk_b = pubkey_hex(&sk_b);

        store
            .upsert_peer(&pk_a, "好友甲", &["摯友".to_string()], true, None)
            .unwrap();
        store
            .upsert_peer(&pk_b, "好友乙", &["同好".to_string()], true, None)
            .unwrap();
        store.update_peer_profile(&pk_a, None, &shared).unwrap();
        let peer_a = store.get_peer(&pk_a).unwrap().unwrap();
        assert_eq!(
            peer_a.profile.as_ref().map(|p| p.occupation.value.as_str()),
            Some("設計師")
        );
        assert!(peer_a.profile.as_ref().unwrap().location.value.is_empty());

        let mut eph = EphemeralStore::new();
        let p_a = store
            .create_local_post_with_visibility(
                &sk_a,
                "好友甲",
                None,
                "甲的日常貼文",
                vec![],
                vec![],
                "friends",
            )
            .unwrap();
        let p_b = store
            .create_local_post_with_visibility(
                &sk_b,
                "好友乙",
                None,
                "乙的日常貼文",
                vec![],
                vec![],
                "friends",
            )
            .unwrap();
        eph.insert_peer_post(&pk_a, p_a.clone());
        eph.insert_peer_post(&pk_b, p_b);

        let friend_only_feed = build_chronological_feed(
            &store,
            &eph,
            &me.pubkey,
            &FeedQueryOptions {
                circle: None,
                include_self: true,
                bypass_rules: true,
                limit: 50,
                author_pubkey: Some(pk_a),
            },
        )
        .unwrap();
        assert_eq!(friend_only_feed.items.len(), 1);
        assert_eq!(friend_only_feed.items[0].post.post_id, p_a.post_id);
    }

    #[test]
    fn test_dm_avatar_password_change_and_filtered_search() {
        let dir = TempDir::new().unwrap();
        let store = LocalStore::open(dir.path()).unwrap();
        let (me, sk_me) = store.init_identity("小美", "old-pass-123").unwrap();

        // 1. 驗證密碼確認與變更登入密碼（不改變身分公鑰）
        assert!(store.verify_identity_password("old-pass-123").unwrap());
        assert!(!store.verify_identity_password("wrong-pw").unwrap());
        store
            .change_identity_password("old-pass-123", "new-pass-456")
            .unwrap();
        assert!(store.unlock_identity("old-pass-123").is_err());
        let (unlocked_me, _) = store.unlock_identity("new-pass-456").unwrap();
        assert_eq!(unlocked_me.pubkey, me.pubkey);

        // 2. 上傳頭像與封面並驗證可從 find_media_file / find_local_own_media_file 取回
        let avatar = store
            .save_local_profile_media(
                &me.pubkey,
                "avatar",
                "avatar.jpg",
                "image/jpeg",
                b"fake-avatar-bytes",
            )
            .unwrap();
        let updated_id = store
            .set_identity_profile_media("avatar", Some(avatar.media_id.clone()))
            .unwrap();
        assert_eq!(
            updated_id.profile.avatar_media_id.as_deref(),
            Some(avatar.media_id.as_str())
        );
        assert!(
            store
                .find_local_own_media_file(&avatar.media_id)
                .unwrap()
                .is_some()
        );

        // 3. 加密私訊儲存、接收驗簽、未讀計數與已讀更新
        let sk_friend = ed25519_dalek::SigningKey::from_bytes(&[22u8; 32]);
        let pk_friend = pubkey_hex(&sk_friend);
        store
            .upsert_peer(&pk_friend, "好友小陳", &["摯友".to_string()], true, None)
            .unwrap();

        let dm_media = store
            .save_dm_media("pending", "chat.png", "image/png", b"dm-img-bytes")
            .unwrap();
        let dm_out = store
            .create_local_dm(
                &sk_me,
                &pk_friend,
                "晚安，看這個網址 https://hereon.app/chat",
                vec![],
                vec![dm_media.clone()],
            )
            .unwrap();
        assert!(crypto::verify_direct_message(&dm_out));
        assert_eq!(dm_out.links.len(), 1);
        assert!(
            store
                .find_local_own_media_file(&dm_media.media_id)
                .unwrap()
                .is_some()
        );

        // 模擬好友寄來一則已簽章私訊
        let mut dm_in = DirectMessage {
            msg_id: "dm-from-friend-1".to_string(),
            sender_pubkey: pk_friend.clone(),
            recipient_pubkey: me.pubkey.clone(),
            content_text: "收到！明天見".to_string(),
            links: vec![],
            media: vec![],
            created_at: dm_out.created_at + 10,
            read_at: None,
            signature: String::new(),
        };
        dm_in.signature = crypto::sign_direct_message(&sk_friend, &dm_in);
        assert!(store.upsert_incoming_dm(&me.pubkey, &dm_in).unwrap());
        assert!(!store.upsert_incoming_dm(&me.pubkey, &dm_in).unwrap());

        let stats_before = store.list_dm_conversation_stats(&me.pubkey).unwrap();
        assert_eq!(stats_before.get(&pk_friend).map(|(_, u)| *u), Some(1));

        let read_ts = store
            .mark_dm_conversation_read(&pk_friend, &me.pubkey)
            .unwrap();
        assert!(read_ts > 0);
        let stats_after = store.list_dm_conversation_stats(&me.pubkey).unwrap();
        assert_eq!(stats_after.get(&pk_friend).map(|(_, u)| *u), Some(0));
        assert_eq!(store.list_dm_messages(&pk_friend, 50).unwrap().len(), 2);

        // 4. 進階搜尋（純媒體類型篩選，無須輸入關鍵字）
        let img = store
            .save_local_media("pending", "pic.png", "image/png", b"post-img-bytes")
            .unwrap();
        store
            .create_local_post(&sk_me, "小美", None, "風景照一張", vec![], vec![img])
            .unwrap();
        store
            .create_local_post(&sk_me, "小美", None, "純文字心情紀錄", vec![], vec![])
            .unwrap();

        let eph = EphemeralStore::new();
        let img_search = search_filtered_feed(
            &store,
            &eph,
            &me.pubkey,
            &SearchOptions {
                query: String::new(),
                circle: None,
                author_pubkey: Some(me.pubkey.clone()),
                media_type: Some("image".to_string()),
                days: Some(7),
                limit: 50,
            },
        )
        .unwrap();
        assert_eq!(img_search.items.len(), 1);
        assert_eq!(img_search.items[0].post.content_text, "風景照一張");
    }

    #[test]
    fn test_password_recovery_key_security_question_and_reset() {
        let dir = TempDir::new().unwrap();
        let store = LocalStore::open(dir.path()).unwrap();

        // 1. 建立帳號並自動產生緊急救援碼，同時設定密碼提示與安全問題
        let (me, sk, rec_key) = store
            .init_identity_with_recovery(
                "忘記密碼測試者",
                "init-pass-1234",
                Some("常用英文加數字"),
                Some("第一隻寵物的名字？"),
                Some("  Mochi   Cat  "),
            )
            .unwrap();
        assert!(rec_key.starts_with("HRN1-"));

        let post = store
            .create_local_post(
                &sk,
                "忘記密碼測試者",
                None,
                "重設密碼後仍應保留的重要貼文",
                vec![],
                vec![],
            )
            .unwrap();

        let status = store.get_recovery_status().unwrap();
        assert!(status.has_recovery_key);
        assert!(status.has_security_question);
        assert_eq!(status.security_question, "第一隻寵物的名字？");
        assert_eq!(status.password_hint, "常用英文加數字");

        // 2. 錯誤救援碼應回傳 Auth 錯誤
        let bad_key = "HRN1-2222-3333-4444-5555-6666-7777";
        assert!(matches!(
            store.reset_password_with_recovery_key(bad_key, "new-pass-1"),
            Err(HereonError::Auth(_))
        ));

        // 3. 使用省略前綴、小寫且無連字號的救援碼重設密碼，確認原公鑰、私鑰與貼文完好無缺
        let stripped = rec_key
            .strip_prefix("HRN1-")
            .unwrap()
            .replace('-', "")
            .to_lowercase();
        let (rec_info, rec_sk) = store
            .reset_password_with_recovery_key(&stripped, "recovered-pw-1")
            .unwrap();
        assert_eq!(rec_info.pubkey, me.pubkey);
        assert_eq!(rec_sk.to_bytes(), sk.to_bytes());
        assert!(store.unlock_identity("init-pass-1234").is_err());
        assert!(store.unlock_identity("recovered-pw-1").is_ok());
        assert_eq!(store.list_persisted_posts(false, 20).unwrap().len(), 1);
        assert_eq!(
            store.list_persisted_posts(false, 20).unwrap()[0].post_id,
            post.post_id
        );

        // 4. 輪替新救援碼後，舊救援碼立即失效、新救援碼有效
        let (new_rec_key, _) = store.regenerate_recovery_key("recovered-pw-1").unwrap();
        assert_ne!(new_rec_key, rec_key);
        assert!(matches!(
            store.reset_password_with_recovery_key(&rec_key, "another-pw"),
            Err(HereonError::Auth(_))
        ));
        assert!(
            store
                .reset_password_with_recovery_key(&new_rec_key, "recovered-pw-2")
                .is_ok()
        );

        // 5. 安全問題答案不區分大小寫與多餘空白，錯誤答案應失敗
        assert!(matches!(
            store.reset_password_with_security_answer("wrong answer", "pw-x"),
            Err(HereonError::Auth(_))
        ));
        let (qa_info, qa_sk) = store
            .reset_password_with_security_answer("mochi cat", "recovered-pw-3")
            .unwrap();
        assert_eq!(qa_info.pubkey, me.pubkey);
        assert_eq!(qa_sk.to_bytes(), sk.to_bytes());
        assert!(store.unlock_identity("recovered-pw-3").is_ok());

        // 6. 清除本機資料後可重新建立全新帳號
        drop(store);
        LocalStore::reset_local_storage(dir.path()).unwrap();
        let fresh_store = LocalStore::open(dir.path()).unwrap();
        assert!(!fresh_store.has_identity().unwrap());
        let (fresh_me, _, _) = fresh_store
            .init_identity_with_recovery("全新開始", "fresh-pass-99", None, None, None)
            .unwrap();
        assert_ne!(fresh_me.pubkey, me.pubkey);
    }

    #[test]
    fn test_dm_delete_tombstone_no_resurrection_and_clear_conversation() {
        let dir_a = TempDir::new().unwrap();
        let dir_b = TempDir::new().unwrap();
        let store_a = LocalStore::open(dir_a.path()).unwrap();
        let store_b = LocalStore::open(dir_b.path()).unwrap();

        let (id_a, sk_a) = store_a.init_identity("甲端", "pass-aaaa-1234").unwrap();
        let (id_b, sk_b) = store_b.init_identity("乙端", "pass-bbbb-1234").unwrap();
        store_a
            .upsert_peer(&id_b.pubkey, "乙端", &["摯友".to_string()], true, None)
            .unwrap();
        store_b
            .upsert_peer(&id_a.pubkey, "甲端", &["摯友".to_string()], true, None)
            .unwrap();

        // 1. 甲端寄送含有附件的私訊給乙端，並模擬乙端同步收到
        let media = store_a
            .save_dm_media("pending", "dm.png", "image/png", b"dm-img-bytes")
            .unwrap();
        let dm_from_a = store_a
            .create_local_dm(
                &sk_a,
                &id_b.pubkey,
                "等會要收回的訊息",
                vec![],
                vec![media.clone()],
            )
            .unwrap();
        assert!(
            store_b
                .upsert_incoming_dm(&id_b.pubkey, &dm_from_a)
                .unwrap()
        );
        assert_eq!(store_b.list_dm_messages(&id_a.pubkey, 50).unwrap().len(), 1);

        // 甲端刪除自己發送的訊息，產生有效簽章墓碑且附件檔案已被刪除
        let (peer_pk, tomb_opt) = store_a.delete_dm_message(&sk_a, &dm_from_a.msg_id).unwrap();
        assert_eq!(peer_pk, id_b.pubkey);
        let tomb = tomb_opt.expect("發送方刪除應產生簽章墓碑");
        assert!(crypto::verify_dm_tombstone(&tomb));
        assert!(
            store_a
                .find_local_own_media_file(&media.media_id)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            store_a
                .list_dm_tombstones_for_sync(&id_a.pubkey, &id_b.pubkey, 20)
                .unwrap()
                .len(),
            1
        );

        // 乙端套用甲端墓碑後該訊息被清除，且後續重複同步該訊息也不會復活
        assert!(
            store_b
                .apply_remote_dm_tombstone(&id_b.pubkey, &tomb)
                .unwrap()
        );
        assert!(
            store_b
                .list_dm_messages(&id_a.pubkey, 50)
                .unwrap()
                .is_empty()
        );
        assert!(
            !store_b
                .upsert_incoming_dm(&id_b.pubkey, &dm_from_a)
                .unwrap()
        );
        assert!(
            store_b
                .list_dm_messages(&id_a.pubkey, 50)
                .unwrap()
                .is_empty()
        );

        // 2. 乙端寄出兩則私訊給甲端；甲端先單獨刪除第 1 則（本機刪除），確認同步重送不會復活
        let dm_b1 = store_b
            .create_local_dm(&sk_b, &id_a.pubkey, "乙端訊息一", vec![], vec![])
            .unwrap();
        let dm_b2 = store_b
            .create_local_dm(&sk_b, &id_a.pubkey, "乙端訊息二", vec![], vec![])
            .unwrap();
        assert!(store_a.upsert_incoming_dm(&id_a.pubkey, &dm_b1).unwrap());
        assert!(store_a.upsert_incoming_dm(&id_a.pubkey, &dm_b2).unwrap());

        let (_, local_tomb) = store_a.delete_dm_message(&sk_a, &dm_b1.msg_id).unwrap();
        assert!(local_tomb.is_none(), "刪除對方訊息不應產生雙端收回簽章墓碑");
        assert!(!store_a.upsert_incoming_dm(&id_a.pubkey, &dm_b1).unwrap());
        assert_eq!(store_a.list_dm_messages(&id_b.pubkey, 50).unwrap().len(), 1);

        // 3. 甲端清空與乙端的整段對話，殘餘訊息歸零且乙端重新補同步也不會復活
        let cleared = store_a.clear_dm_conversation(&id_b.pubkey).unwrap();
        assert_eq!(cleared, 1);
        assert!(
            store_a
                .list_dm_messages(&id_b.pubkey, 50)
                .unwrap()
                .is_empty()
        );
        assert!(!store_a.upsert_incoming_dm(&id_a.pubkey, &dm_b2).unwrap());
    }

    #[test]
    fn test_constant_time_eq_and_secret_zeroize() {
        use zeroize::{Zeroize, Zeroizing};

        assert!(crypto::constant_time_eq("token-abc-123", "token-abc-123"));
        assert!(!crypto::constant_time_eq("token-abc-123", "token-abc-124"));
        assert!(!crypto::constant_time_eq("token-abc-123", "token-abc-12"));
        assert!(!crypto::constant_time_eq("", "non-empty"));
        assert!(crypto::constant_time_eq("", ""));

        let mut buf = [0xAAu8; 32];
        buf.zeroize();
        assert_eq!(buf, [0u8; 32]);

        let wrapped = Zeroizing::new([0x55u8; 32]);
        assert_eq!(wrapped.len(), 32);
        drop(wrapped);
    }
}
