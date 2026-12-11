//! Hereon 本機白箱透明推薦引擎（On-Device Recommender）。
//!
//! 所有興趣分析、瀏覽習慣學習與排序運算 100% 在使用者本機執行，
//! 絕不上傳任何行為側寫至雲端，並清楚顯示每一則貼文的推薦理由。

use crate::crypto::verify_post;
use crate::db::LocalStore;
use crate::error::Result;
use crate::feed::{EphemeralStore, merge_single_reactions_for_target};
use crate::models::{
    FeedItem, FeedQueryOptions, FeedResult, FilterRule, Peer, Post, RecommendationReasonItem,
    RecommenderProfile, RelationshipStatus, UserInterest,
};
use chrono::Utc;
use std::collections::{HashMap, HashSet};

/// 常見繁體中文／英文停用字，避免無意義字詞污染本機興趣詞庫。
const STOPWORDS: &[&str] = &[
    "我們",
    "你們",
    "他們",
    "這個",
    "那個",
    "什麼",
    "怎麼",
    "為什麼",
    "因為",
    "所以",
    "但是",
    "如果",
    "就是",
    "真的",
    "今天",
    "昨天",
    "明天",
    "現在",
    "已經",
    "可以",
    "沒有",
    "不是",
    "非常",
    "很多",
    "一個",
    "一些",
    "這篇",
    "這裡",
    "那裡",
    "時候",
    "覺得",
    "看到",
    "大家",
    "the",
    "and",
    "for",
    "with",
    "that",
    "this",
    "from",
    "have",
    "are",
    "was",
    "you",
    "your",
    "http",
    "https",
    "www",
    "com",
    "org",
];

/// 從貼文內文、標籤與超連結標題中萃取精煉關鍵字（支援繁體中文 2–3 字片語、英文單字與 `#標籤`）。
pub fn extract_keywords(text: &str, tags: &[String], link_titles: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut push_kw = |kw: String| {
        let clean = kw.trim().to_lowercase();
        if clean.chars().count() >= 2
            && !STOPWORDS.contains(&clean.as_str())
            && seen.insert(clean.clone())
        {
            out.push(clean);
        }
    };

    for t in tags {
        push_kw(t.clone());
    }

    let mut combined = String::from(text);
    for title in link_titles {
        combined.push(' ');
        combined.push_str(title);
    }

    // 1. 英文單字萃取
    for token in combined.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-') {
        if token.len() >= 2 && token.chars().any(|c| c.is_ascii_alphabetic()) {
            push_kw(token.to_string());
        }
    }

    // 2. 中日漢字連續字元片語切分（2 字與 3 字滑動詞元）及日文片假名詞彙
    let mut cjk_run: Vec<char> = Vec::new();
    let flush_cjk = |run: &mut Vec<char>, push: &mut dyn FnMut(String)| {
        if run.len() >= 2 {
            if run.len() <= 4 {
                push(run.iter().collect());
            }
            for win in run.windows(2) {
                push(win.iter().collect());
            }
            for win in run.windows(3) {
                push(win.iter().collect());
            }
        }
        run.clear();
    };

    let mut katakana_run: Vec<char> = Vec::new();
    let flush_katakana = |run: &mut Vec<char>, push: &mut dyn FnMut(String)| {
        if run.len() >= 2 {
            push(run.iter().collect());
        }
        run.clear();
    };

    for ch in combined.chars() {
        if ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
            cjk_run.push(ch);
            flush_katakana(&mut katakana_run, &mut push_kw);
        } else if ('\u{30A0}'..='\u{30FF}').contains(&ch) && ch != '・' {
            katakana_run.push(ch);
            flush_cjk(&mut cjk_run, &mut push_kw);
        } else {
            flush_cjk(&mut cjk_run, &mut push_kw);
            flush_katakana(&mut katakana_run, &mut push_kw);
        }
    }
    flush_cjk(&mut cjk_run, &mut push_kw);
    flush_katakana(&mut katakana_run, &mut push_kw);

    out.truncate(18);
    out
}

/// 讀取完整的本機推薦引擎狀態與詞庫（供「推薦調音台」呈現）。
pub fn get_recommender_profile(store: &LocalStore) -> Result<RecommenderProfile> {
    let settings = store.get_settings()?;
    let interests = store.list_user_interests()?;
    let total_signals = store.count_interactions()?;
    Ok(RecommenderProfile {
        learning_enabled: settings.learning_enabled,
        preferred_media: settings.preferred_media,
        freshness_weight: settings.rec_freshness_weight,
        interest_weight: settings.rec_interest_weight,
        media_weight: settings.rec_media_weight,
        affinity_weight: settings.rec_affinity_weight,
        interests,
        total_signals,
    })
}

/// 建構「為你推薦（本機白箱演算法）」動態流，含公開二跳探索貼文與透明推薦理由。
pub fn build_recommended_feed(
    store: &LocalStore,
    ephemeral: &EphemeralStore,
    own_pubkey: &str,
    opts: &FeedQueryOptions,
) -> Result<FeedResult> {
    let settings = store.get_settings()?;
    let peers = store.list_peers()?;
    let peer_map: HashMap<String, Peer> = peers
        .into_iter()
        .map(|p| (p.peer_pubkey.clone(), p))
        .collect();

    let mut candidate_posts: HashMap<String, Post> = HashMap::new();
    let mut discovery_ids: HashSet<String> = HashSet::new();

    // 1. 本機貼文與（若開啟快取）允許好友的快取貼文
    for post in store.list_persisted_posts(settings.cache_peer_posts, 500)? {
        if post.author_pubkey == own_pubkey {
            candidate_posts.insert(post.post_id.clone(), post);
        } else if let Some(peer) = peer_map.get(&post.author_pubkey)
            && peer.is_allowed
            && peer.relationship == RelationshipStatus::Accepted
            && !store.is_post_tombstoned(&post.post_id)?
        {
            candidate_posts.insert(post.post_id.clone(), post);
        }
    }

    // 2. 在線正式好友記憶體貼文
    for (pk, state) in &ephemeral.peers {
        let Some(peer) = peer_map.get(pk) else {
            continue;
        };
        if !peer.is_allowed || peer.relationship != RelationshipStatus::Accepted {
            continue;
        }
        for post in state.posts.values() {
            if !store.is_post_tombstoned(&post.post_id)? {
                candidate_posts
                    .entry(post.post_id.clone())
                    .or_insert_with(|| post.clone());
            }
        }
    }

    // 3. 若未指定特定好友分圈或特定作者，加入「好友圈二跳探索」的已驗簽公開貼文
    let target_author = opts
        .author_pubkey
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let allow_public_discovery =
        target_author.is_none() && matches!(opts.circle.as_deref(), None | Some("") | Some("全部"));
    if allow_public_discovery {
        for (via_pk, post) in ephemeral.public_discovery_posts.values() {
            let via_allowed = peer_map
                .get(via_pk)
                .is_some_and(|p| p.is_allowed && p.relationship == RelationshipStatus::Accepted);
            let author_blocked = store.is_peer_blocked(&post.author_pubkey).unwrap_or(false);
            if via_allowed
                && !author_blocked
                && post.visibility == "public"
                && !store.is_post_tombstoned(&post.post_id)?
                && verify_post(post)
                && !candidate_posts.contains_key(&post.post_id)
            {
                discovery_ids.insert(post.post_id.clone());
                candidate_posts.insert(post.post_id.clone(), post.clone());
            }
        }
    }

    let persisted_comments = store.list_persisted_comments_grouped()?;
    let persisted_reactions = store.list_persisted_reactions_grouped()?;
    let reach_counts = store.list_own_post_reach_counts(own_pubkey)?;
    let rules = store.list_filter_rules()?;
    let interests = store.list_user_interests()?;
    let recent_signals = store.list_recent_interactions(300)?;

    // 統計作者親密度與被明確點選「減少推薦」之貼文
    let mut author_affinity: HashMap<String, f64> = HashMap::new();
    let mut disliked_posts: HashSet<String> = HashSet::new();
    let mut video_signal_count: usize = 0;
    let mut image_signal_count: usize = 0;

    for (sig, _) in &recent_signals {
        if sig.event_type == "not_interested" {
            if !sig.post_id.is_empty() {
                disliked_posts.insert(sig.post_id.clone());
            }
            if !sig.author_pubkey.is_empty() {
                let entry = author_affinity
                    .entry(sig.author_pubkey.clone())
                    .or_insert(0.0);
                *entry = (*entry - 2.0).max(-4.0);
            }
        } else {
            if !sig.author_pubkey.is_empty() {
                let boost = match sig.event_type.as_str() {
                    "comment" => 2.0,
                    "like" | "video_play" => 1.5,
                    _ => 0.7,
                };
                *author_affinity
                    .entry(sig.author_pubkey.clone())
                    .or_insert(0.0) += boost;
            }
            if sig.media_type == "video" {
                video_signal_count += 1;
            } else if sig.media_type == "image" {
                image_signal_count += 1;
            }
        }
    }

    let active_rules: Vec<&FilterRule> = if opts.bypass_rules {
        Vec::new()
    } else {
        rules.iter().filter(|r| r.enabled).collect()
    };
    let media_only_enabled = active_rules.iter().any(|r| r.rule_type == "media_only");
    let mute_patterns: Vec<String> = active_rules
        .iter()
        .filter(|r| r.rule_type == "mute_keyword")
        .map(|r| r.pattern.to_lowercase())
        .collect();

    let now = Utc::now().timestamp();
    let mut filtered_out_count = 0usize;
    let mut items: Vec<FeedItem> = Vec::new();

    for post in candidate_posts.into_values() {
        if let Some(ref target_pk) = target_author
            && post.author_pubkey != *target_pk
        {
            continue;
        }
        let is_self = post.author_pubkey == own_pubkey;
        let is_discovery = discovery_ids.contains(&post.post_id);
        let peer_opt = peer_map.get(&post.author_pubkey);

        if !is_self && !is_discovery {
            let Some(peer) = peer_opt else {
                continue;
            };
            if !peer.is_allowed || peer.relationship != RelationshipStatus::Accepted {
                continue;
            }
        }

        // 分圈視角過濾（若指定特定作者則略過分圈過濾）
        if target_author.is_none() {
            match opts.circle.as_deref() {
                Some("__self__") => {
                    if !is_self {
                        continue;
                    }
                }
                Some(circle) if !circle.is_empty() && circle != "全部" => {
                    if is_self {
                        if !opts.include_self {
                            continue;
                        }
                    } else if let Some(peer) = peer_opt {
                        if !peer.circles.iter().any(|c| c == circle) {
                            continue;
                        }
                    } else {
                        continue;
                    }
                }
                _ => {}
            }
        }

        if !opts.bypass_rules {
            if media_only_enabled && post.media.is_empty() {
                filtered_out_count += 1;
                continue;
            }
            let content_lower = post.content_text.to_lowercase();
            let links_lower = post
                .links
                .iter()
                .map(|l| format!("{} {}", l.title, l.url).to_lowercase())
                .collect::<Vec<_>>()
                .join(" ");
            if mute_patterns
                .iter()
                .any(|pat| content_lower.contains(pat) || links_lower.contains(pat))
            {
                filtered_out_count += 1;
                continue;
            }
        }

        // 合併留言與心情回饋（含編輯較新覆寫、單人限一種心情）
        let mut comment_map: HashMap<String, crate::models::Comment> = HashMap::new();
        if let Some(cs) = persisted_comments.get(&post.post_id) {
            for c in cs {
                comment_map.insert(c.comment_id.clone(), c.clone());
            }
        }
        for c in ephemeral.global_comments.values() {
            if c.post_id == post.post_id {
                let replace = comment_map
                    .get(&c.comment_id)
                    .is_none_or(|prev| c.updated_at >= prev.updated_at);
                if replace {
                    comment_map.insert(c.comment_id.clone(), c.clone());
                }
            }
        }
        let mut comments: Vec<crate::models::Comment> = comment_map.into_values().collect();
        comments.sort_by_key(|c| c.created_at);

        let reactions =
            merge_single_reactions_for_target(&post.post_id, &persisted_reactions, ephemeral);
        let mut comment_reactions: HashMap<String, Vec<crate::models::Reaction>> = HashMap::new();
        for c in &comments {
            let cid_key = format!("comment:{}", c.comment_id);
            let cr = merge_single_reactions_for_target(&cid_key, &persisted_reactions, ephemeral);
            if !cr.is_empty() {
                comment_reactions.insert(c.comment_id.clone(), cr);
            }
        }
        let reach_count = if is_self {
            Some(reach_counts.get(&post.post_id).copied().unwrap_or(0))
        } else {
            None
        };

        // === 白箱透明分數計算 ===
        let (score, reasons, reason_items) = score_post_transparently(
            &post,
            now,
            &settings,
            &interests,
            &author_affinity,
            &disliked_posts,
            video_signal_count,
            image_signal_count,
            is_discovery,
            reactions.len(),
            comments.len(),
        );

        let verified = verify_post(&post);
        let author_online = is_self
            || ephemeral
                .peers
                .get(&post.author_pubkey)
                .is_some_and(|st| st.online);
        let author_circles = peer_opt.map(|p| p.circles.clone()).unwrap_or_default();
        let display_author_name = if is_self {
            if post.author_name.is_empty() {
                "我".to_string()
            } else {
                post.author_name.clone()
            }
        } else {
            peer_opt
                .map(|p| p.alias.clone())
                .unwrap_or_else(|| post.author_name.clone())
        };

        items.push(FeedItem {
            post,
            comments,
            reactions,
            verified,
            pinned_by_rule: None,
            author_online,
            author_circles,
            display_author_name,
            recommendation_score: Some(score),
            recommendation_reasons: reasons,
            recommendation_reason_items: reason_items,
            is_public_discovery: is_discovery,
            reach_count,
            comment_reactions,
        });
    }

    items.sort_by(|a, b| {
        let sa = a.recommendation_score.unwrap_or(0.0);
        let sb = b.recommendation_score.unwrap_or(0.0);
        sb.partial_cmp(&sa)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.post.created_at.cmp(&a.post.created_at))
    });

    if opts.limit > 0 && items.len() > opts.limit {
        items.truncate(opts.limit);
    }

    Ok(FeedResult {
        items,
        filtered_out_count,
        rules_active: !active_rules.is_empty(),
    })
}

#[allow(clippy::too_many_arguments)]
fn score_post_transparently(
    post: &Post,
    now: i64,
    settings: &crate::models::AppSettings,
    interests: &[UserInterest],
    author_affinity: &HashMap<String, f64>,
    disliked_posts: &HashSet<String>,
    video_signal_count: usize,
    image_signal_count: usize,
    is_discovery: bool,
    reaction_count: usize,
    comment_count: usize,
) -> (f64, Vec<String>, Vec<RecommendationReasonItem>) {
    let mut reasons: Vec<String> = Vec::new();
    let mut reason_items: Vec<RecommendationReasonItem> = Vec::new();
    let age_hours = ((now - post.created_at).max(0) as f64) / 3600.0;
    let freshness = (-age_hours / 36.0).exp() * 3.0 * settings.rec_freshness_weight;

    // 關鍵字與標籤比對
    let searchable = format!(
        "{} {} {}",
        post.content_text.to_lowercase(),
        post.tags.join(" ").to_lowercase(),
        post.links
            .iter()
            .map(|l| format!("{} {}", l.title, l.url).to_lowercase())
            .collect::<Vec<_>>()
            .join(" ")
    );

    let mut keyword_hits: Vec<(String, f64, bool)> = Vec::new();
    let mut interest_sum = 0.0;
    for item in interests {
        if searchable.contains(&item.keyword) {
            let bonus = if item.source == "manual" {
                item.weight * 1.4
            } else {
                item.weight
            };
            interest_sum += bonus;
            keyword_hits.push((item.keyword.clone(), bonus, item.source == "manual"));
        }
    }
    keyword_hits.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    for (kw, w, is_manual) in keyword_hits.into_iter().take(2) {
        if w > 0.0 {
            if is_manual {
                reasons.push(format!("符合自訂興趣「{kw}」"));
                reason_items.push(RecommendationReasonItem {
                    code: "manual_interest".to_string(),
                    param: Some(kw),
                });
            } else {
                reasons.push(format!("符合近期瀏覽關鍵字「{kw}」"));
                reason_items.push(RecommendationReasonItem {
                    code: "learned_interest".to_string(),
                    param: Some(kw),
                });
            }
        }
    }
    let interest_score = interest_sum.clamp(-6.0, 14.0) * settings.rec_interest_weight;

    // 媒體偏好計算（手動偏好 + 瀏覽習慣比例）
    let has_video = post.media.iter().any(|m| m.media_type == "video");
    let has_image = post.media.iter().any(|m| m.media_type == "image");
    let mut media_base = 0.0;

    match settings.preferred_media.as_str() {
        "video" if has_video => {
            media_base += 2.8;
            reasons.push("影音優先推薦".to_string());
            reason_items.push(RecommendationReasonItem {
                code: "prefer_video".to_string(),
                param: None,
            });
        }
        "image" if has_image => {
            media_base += 2.2;
            reasons.push("相片優先推薦".to_string());
            reason_items.push(RecommendationReasonItem {
                code: "prefer_image".to_string(),
                param: None,
            });
        }
        "text" if post.media.is_empty() => {
            media_base += 1.6;
            reasons.push("純文字深度閱讀".to_string());
            reason_items.push(RecommendationReasonItem {
                code: "prefer_text".to_string(),
                param: None,
            });
        }
        _ => {
            if has_video && video_signal_count >= 2 {
                media_base += 1.8;
                reasons.push("依你常看影音推薦".to_string());
                reason_items.push(RecommendationReasonItem {
                    code: "habit_video".to_string(),
                    param: None,
                });
            } else if has_image && image_signal_count >= 2 {
                media_base += 1.2;
                reasons.push("圖文精彩內容".to_string());
                reason_items.push(RecommendationReasonItem {
                    code: "habit_image".to_string(),
                    param: None,
                });
            } else if has_video || has_image {
                media_base += 0.6;
            }
        }
    }
    let media_score = media_base * settings.rec_media_weight;

    // 作者親密度
    let raw_aff = author_affinity
        .get(&post.author_pubkey)
        .copied()
        .unwrap_or(0.0);
    let affinity_score = if raw_aff >= 0.0 {
        (1.0 + raw_aff).ln() * settings.rec_affinity_weight
    } else {
        raw_aff * settings.rec_affinity_weight
    };
    if raw_aff >= 2.0 {
        reasons.push("常互動好友".to_string());
        reason_items.push(RecommendationReasonItem {
            code: "close_friend".to_string(),
            param: None,
        });
    }

    // 本機互動熱度微調
    let engagement = ((reaction_count + comment_count * 2) as f64).min(8.0) * 0.15;

    let penalty = if disliked_posts.contains(&post.post_id) {
        reasons.push("已依「減少推薦」降權".to_string());
        reason_items.push(RecommendationReasonItem {
            code: "not_interested_penalty".to_string(),
            param: None,
        });
        -12.0
    } else {
        0.0
    };

    if is_discovery {
        reasons.push("好友圈公開探索".to_string());
        reason_items.push(RecommendationReasonItem {
            code: "public_discovery".to_string(),
            param: None,
        });
    }
    if reasons.is_empty() {
        reasons.push("近期最新動態".to_string());
        reason_items.push(RecommendationReasonItem {
            code: "recent_latest".to_string(),
            param: None,
        });
    }

    let total = freshness + interest_score + media_score + affinity_score + engagement + penalty;
    ((total * 100.0).round() / 100.0, reasons, reason_items)
}
