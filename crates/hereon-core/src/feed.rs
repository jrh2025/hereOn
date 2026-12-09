//! Hereon 執行期記憶體儲存（EphemeralStore）與純時間軸無演算法組合引擎。

use crate::crypto::{
    verify_comment, verify_comment_tombstone, verify_post, verify_reaction, verify_tombstone,
};
use crate::db::LocalStore;
use crate::error::Result;
use crate::models::{
    Comment, CommentTombstone, FeedItem, FeedQueryOptions, FeedResult, FilterRule,
    FriendSuggestionItem, Peer, PeerConnectionStatus, Post, PostSource, PostTombstone, Reaction,
    RelationshipStatus, SearchOptions, SuggestedFriend,
};
use chrono::Utc;
use std::collections::{HashMap, HashSet};

/// 單一在線好友於記憶體中的即時動態狀態（嚴格模式離線即清空）。
#[derive(Debug, Clone)]
pub struct PeerRuntimeState {
    pub online: bool,
    pub transport: String,
    pub last_seen_at: i64,
    pub posts: HashMap<String, Post>,
    pub comments: HashMap<String, Comment>,
    pub reactions: HashMap<String, Reaction>,
    /// 暫存的遠端媒體位元組（`media_id -> (mime_type, bytes)`）。
    pub media_bytes: HashMap<String, (String, Vec<u8>)>,
}

impl Default for PeerRuntimeState {
    fn default() -> Self {
        Self {
            online: false,
            transport: "offline".to_string(),
            last_seen_at: 0,
            posts: HashMap::new(),
            comments: HashMap::new(),
            reactions: HashMap::new(),
            media_bytes: HashMap::new(),
        }
    }
}

/// 執行期記憶體儲存（專責「裝置在線即同步讀取、離線即中斷抹除」模型）。
#[derive(Debug, Default)]
pub struct EphemeralStore {
    pub peers: HashMap<String, PeerRuntimeState>,
    /// 本次執行期收到的所有留言（依 `comment_id` 去重，支援對本地貼文與記憶體貼文的即時留言）。
    pub global_comments: HashMap<String, Comment>,
    /// 本次執行期收到的所有表情（依 `reaction_id` 去重）。
    pub global_reactions: HashMap<String, Reaction>,
    /// 好友圈二跳探索而來的公開貼文（`post_id -> (via_peer_pubkey, Post)`，限 `visibility == "public"`）。
    pub public_discovery_posts: HashMap<String, (String, Post)>,
    /// 來自在線好友分享的跨網路可推薦朋友清單（`via_peer_pubkey -> Vec<FriendSuggestionItem>`）。
    pub friend_suggestions_by_peer: HashMap<String, Vec<FriendSuggestionItem>>,
}

impl EphemeralStore {
    /// 建立空的記憶體儲存。
    pub fn new() -> Self {
        Self::default()
    }

    /// 標記好友節點上線並更新連線傳輸通道類型（`direct` / `relay`）。
    pub fn mark_peer_online(&mut self, peer_pubkey: &str, transport: &str) {
        let entry = self.peers.entry(peer_pubkey.to_string()).or_default();
        entry.online = true;
        entry.transport = transport.to_string();
        entry.last_seen_at = Utc::now().timestamp();
    }

    /// 好友離線或斷開：若 `clear_data` 為 `true`（嚴格即時模式），立刻從 RAM 清除其貼文與媒體。
    pub fn mark_peer_offline(&mut self, peer_pubkey: &str, clear_data: bool) {
        if clear_data {
            self.peers.remove(peer_pubkey);
            self.friend_suggestions_by_peer.remove(peer_pubkey);
            self.global_comments
                .retain(|_, c| c.author_pubkey != peer_pubkey);
            self.global_reactions
                .retain(|_, r| r.author_pubkey != peer_pubkey);
        } else if let Some(entry) = self.peers.get_mut(peer_pubkey) {
            entry.online = false;
            entry.transport = "offline".to_string();
        }
    }

    /// 寫入經過 Ed25519 驗簽的好友貼文至記憶體（支持編輯覆蓋更新）。
    pub fn insert_peer_post(&mut self, peer_pubkey: &str, mut post: Post) {
        if !verify_post(&post) {
            return;
        }
        post.source = PostSource::Ephemeral;
        let entry = self.peers.entry(peer_pubkey.to_string()).or_default();
        entry.last_seen_at = Utc::now().timestamp();
        if let Some(prev) = entry.posts.get(&post.post_id) {
            if prev.updated_at > post.updated_at {
                return;
            }
        }
        entry.posts.insert(post.post_id.clone(), post);
    }

    /// 寫入經過 Ed25519 驗簽的留言至記憶體（支援編輯版本覆蓋）。
    pub fn insert_comment(&mut self, comment: Comment) {
        if !verify_comment(&comment) {
            return;
        }
        if let Some(prev) = self.global_comments.get(&comment.comment_id) {
            if prev.updated_at > comment.updated_at {
                return;
            }
        }
        self.global_comments
            .insert(comment.comment_id.clone(), comment);
    }

    /// 寫入經過 Ed25519 驗簽的表情狀態至記憶體（僅接受較新的狀態）。
    pub fn insert_reaction(&mut self, reaction: Reaction) {
        if !verify_reaction(&reaction) {
            return;
        }
        // 同一人對同一目標僅保留最新一筆表情紀錄
        let dup_keys: Vec<String> = self
            .global_reactions
            .iter()
            .filter(|(_, prev)| {
                prev.post_id == reaction.post_id
                    && prev.author_pubkey == reaction.author_pubkey
                    && prev.reaction_id != reaction.reaction_id
            })
            .map(|(k, _)| k.clone())
            .collect();
        for key in dup_keys {
            if let Some(prev) = self.global_reactions.get(&key) {
                if prev.updated_at > reaction.updated_at {
                    return;
                }
            }
            self.global_reactions.remove(&key);
        }
        if let Some(prev) = self.global_reactions.get(&reaction.reaction_id) {
            if prev.updated_at > reaction.updated_at {
                return;
            }
        }
        self.global_reactions
            .insert(reaction.reaction_id.clone(), reaction);
    }

    /// 寫入通過 SHA-256 驗證的遠端媒體位元組至記憶體。
    pub fn insert_media_bytes(
        &mut self,
        peer_pubkey: &str,
        media_id: &str,
        mime_type: String,
        bytes: Vec<u8>,
    ) {
        let entry = self.peers.entry(peer_pubkey.to_string()).or_default();
        entry
            .media_bytes
            .insert(media_id.to_string(), (mime_type, bytes));
    }

    /// 從記憶體尋找媒體位元組。
    pub fn get_media_bytes(&self, media_id: &str) -> Option<&(String, Vec<u8>)> {
        for state in self.peers.values() {
            if let Some(hit) = state.media_bytes.get(media_id) {
                return Some(hit);
            }
        }
        None
    }

    /// 寫入經過 Ed25519 驗簽的公開探索貼文（二跳轉推，上限 100 則）。
    pub fn insert_public_discovery_post(&mut self, via_peer_pubkey: &str, mut post: Post) {
        if post.visibility != "public" || !verify_post(&post) {
            return;
        }
        post.source = PostSource::Ephemeral;
        self.public_discovery_posts
            .insert(post.post_id.clone(), (via_peer_pubkey.to_string(), post));
        if self.public_discovery_posts.len() > 100 {
            let mut items: Vec<(String, i64)> = self
                .public_discovery_posts
                .iter()
                .map(|(id, (_, p))| (id.clone(), p.created_at))
                .collect();
            items.sort_by(|a, b| b.1.cmp(&a.1));
            for (id, _) in items.into_iter().skip(100) {
                self.public_discovery_posts.remove(&id);
            }
        }
    }

    /// 寫入由在線好友分享過來的朋友推薦名單（支援不同網路／非同 Wi-Fi 的跨網朋友推薦）。
    pub fn insert_friend_suggestions(
        &mut self,
        via_peer_pubkey: &str,
        items: Vec<FriendSuggestionItem>,
    ) {
        self.friend_suggestions_by_peer
            .insert(via_peer_pubkey.to_string(), items);
    }

    /// 彙整所有在線好友提供的名單，計算共同好友數與顯示「你可能認識的人」。
    pub fn list_friend_suggestions(
        &self,
        own_pubkey: &str,
        peers: &[Peer],
    ) -> Vec<SuggestedFriend> {
        let mut known_pks: HashSet<String> = HashSet::new();
        known_pks.insert(own_pubkey.to_string());
        let mut allowed_alias: HashMap<String, String> = HashMap::new();
        for p in peers {
            known_pks.insert(p.peer_pubkey.clone());
            if p.is_allowed && p.relationship == RelationshipStatus::Accepted {
                allowed_alias.insert(p.peer_pubkey.clone(), p.alias.clone());
            }
        }

        let mut grouped: HashMap<String, (FriendSuggestionItem, Vec<String>)> = HashMap::new();
        for (via_pk, list) in &self.friend_suggestions_by_peer {
            let Some(mutual_name) = allowed_alias.get(via_pk) else {
                continue;
            };
            for item in list {
                let clean_pk = item.pubkey.trim().to_ascii_lowercase();
                if clean_pk.is_empty()
                    || item.ticket_encoded.trim().is_empty()
                    || known_pks.contains(&clean_pk)
                {
                    continue;
                }
                let entry = grouped.entry(clean_pk).or_insert_with(|| {
                    (
                        FriendSuggestionItem {
                            pubkey: item.pubkey.trim().to_ascii_lowercase(),
                            display_name: item.display_name.clone(),
                            bio: item.bio.clone(),
                            ticket_encoded: item.ticket_encoded.clone(),
                        },
                        Vec::new(),
                    )
                });
                if !entry.1.contains(mutual_name) {
                    entry.1.push(mutual_name.clone());
                }
            }
        }

        let mut suggestions: Vec<SuggestedFriend> = grouped
            .into_values()
            .map(|(item, mutual_friends)| {
                let mutual_count = mutual_friends.len();
                SuggestedFriend {
                    pubkey: item.pubkey,
                    display_name: item.display_name,
                    bio: item.bio,
                    ticket_encoded: item.ticket_encoded,
                    mutual_friends,
                    mutual_count,
                }
            })
            .collect();

        suggestions.sort_by(|a, b| {
            b.mutual_count
                .cmp(&a.mutual_count)
                .then_with(|| a.display_name.cmp(&b.display_name))
        });
        suggestions
    }

    /// 列出本機記憶體中的所有公開探索貼文（供轉發或推薦使用）。
    pub fn list_public_discovery_posts(&self, limit: usize) -> Vec<Post> {
        let mut posts: Vec<Post> = self
            .public_discovery_posts
            .values()
            .map(|(_, p)| p.clone())
            .collect();
        posts.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        posts.truncate(limit);
        posts
    }

    /// 尋找某個遠端 `media_id` 所屬的在線好友公鑰，供按需即時拉取（含留言附件）。
    pub fn find_owner_peer_for_media(&self, media_id: &str) -> Option<String> {
        for (pk, state) in &self.peers {
            for post in state.posts.values() {
                if post.media.iter().any(|m| m.media_id == media_id) {
                    return Some(pk.clone());
                }
            }
        }
        for comment in self.global_comments.values() {
            if comment.media.iter().any(|m| m.media_id == media_id) {
                return Some(comment.author_pubkey.clone());
            }
        }
        for (_, (via_pk, post)) in &self.public_discovery_posts {
            if post.media.iter().any(|m| m.media_id == media_id) {
                return Some(via_pk.clone());
            }
        }
        None
    }

    /// 套用簽章刪文墓碑，立即從記憶體抹除該貼文、媒體與互動。
    pub fn apply_tombstone(&mut self, tombstone: &PostTombstone) -> bool {
        if !verify_tombstone(tombstone) {
            return false;
        }
        let mut removed = false;
        let mut removed_comment_targets: Vec<String> = Vec::new();
        for state in self.peers.values_mut() {
            if let Some(post) = state.posts.get(&tombstone.post_id) {
                if post.author_pubkey == tombstone.author_pubkey {
                    let media_ids: Vec<String> =
                        post.media.iter().map(|m| m.media_id.clone()).collect();
                    for mid in media_ids {
                        state.media_bytes.remove(&mid);
                    }
                    state.posts.remove(&tombstone.post_id);
                    removed = true;
                }
            }
        }
        for c in self.global_comments.values() {
            if c.post_id == tombstone.post_id {
                removed_comment_targets.push(format!("comment:{}", c.comment_id));
            }
        }
        self.global_comments
            .retain(|_, c| c.post_id != tombstone.post_id);
        self.global_reactions
            .retain(|_, r| r.post_id != tombstone.post_id && !removed_comment_targets.contains(&r.post_id));
        if self
            .public_discovery_posts
            .get(&tombstone.post_id)
            .is_some_and(|(_, p)| p.author_pubkey == tombstone.author_pubkey)
        {
            self.public_discovery_posts.remove(&tombstone.post_id);
            removed = true;
        }
        removed
    }

    /// 套用留言刪除墓碑，立即從記憶體抹除該留言及其表情與附件。
    pub fn apply_comment_tombstone(&mut self, tombstone: &CommentTombstone) -> bool {
        if !verify_comment_tombstone(tombstone) {
            return false;
        }
        let Some(existing) = self.global_comments.get(&tombstone.comment_id) else {
            return false;
        };
        if existing.author_pubkey != tombstone.author_pubkey {
            return false;
        }
        let removed_comment = self.global_comments.remove(&tombstone.comment_id);
        if let Some(c) = removed_comment {
            if let Some(state) = self.peers.get_mut(&c.author_pubkey) {
                for m in &c.media {
                    state.media_bytes.remove(&m.media_id);
                }
            }
        }
        let reaction_target = format!("comment:{}", tombstone.comment_id);
        self.global_reactions
            .retain(|_, r| r.post_id != reaction_target);
        true
    }

    /// 查詢指定好友目前執行期連線狀態。
    pub fn peer_status(&self, peer_pubkey: &str) -> PeerConnectionStatus {
        match self.peers.get(peer_pubkey) {
            Some(st) => PeerConnectionStatus {
                peer_pubkey: peer_pubkey.to_string(),
                online: st.online,
                transport: st.transport.clone(),
                last_seen_at: if st.last_seen_at > 0 {
                    Some(st.last_seen_at)
                } else {
                    None
                },
                ephemeral_post_count: st.posts.len(),
            },
            None => PeerConnectionStatus {
                peer_pubkey: peer_pubkey.to_string(),
                online: false,
                transport: "offline".to_string(),
                last_seen_at: None,
                ephemeral_post_count: 0,
            },
        }
    }
}

/// 組合純時間軸動態牆（嚴格依照 `created_at DESC`，完全無黑箱推薦演算法）。
pub fn build_chronological_feed(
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

    let mut merged: HashMap<String, Post> = HashMap::new();

    // 1. 載入持久化貼文（本人貼文 + 若開啟快取則包含允許好友快取）
    let persisted = store.list_persisted_posts(settings.cache_peer_posts, 500)?;
    for post in persisted {
        if post.author_pubkey == own_pubkey {
            merged.insert(post.post_id.clone(), post);
        } else if let Some(peer) = peer_map.get(&post.author_pubkey) {
            if peer.is_allowed
                && peer.relationship == RelationshipStatus::Accepted
                && !store.is_post_tombstoned(&post.post_id)?
            {
                merged.insert(post.post_id.clone(), post);
            }
        }
    }

    // 2. 合併記憶體在線好友貼文（若對方已互加好友且允許中；已存在則以即時記憶體為補充或去重）
    for (pk, state) in &ephemeral.peers {
        let Some(peer) = peer_map.get(pk) else {
            continue;
        };
        if !peer.is_allowed || peer.relationship != RelationshipStatus::Accepted {
            continue;
        }
        for post in state.posts.values() {
            if !store.is_post_tombstoned(&post.post_id)? {
                let replace = merged
                    .get(&post.post_id)
                    .is_none_or(|prev| post.updated_at >= prev.updated_at);
                if replace {
                    merged.insert(post.post_id.clone(), post.clone());
                }
            }
        }
    }

    let persisted_comments = store.list_persisted_comments_grouped()?;
    let persisted_reactions = store.list_persisted_reactions_grouped()?;
    let reach_counts = store.list_own_post_reach_counts(own_pubkey)?;
    let rules = store.list_filter_rules()?;

    assemble_feed_result(
        merged.into_values().collect(),
        &peer_map,
        ephemeral,
        &persisted_comments,
        &persisted_reactions,
        &reach_counts,
        &rules,
        own_pubkey,
        opts,
    )
}

/// 統一全文檢索（維持既有函式簽名，內部委派至支援進階篩選的 `search_filtered_feed`）。
pub fn search_unified_feed(
    store: &LocalStore,
    ephemeral: &EphemeralStore,
    own_pubkey: &str,
    query: &str,
    circle: Option<&str>,
    limit: usize,
) -> Result<FeedResult> {
    search_filtered_feed(
        store,
        ephemeral,
        own_pubkey,
        &SearchOptions {
            query: query.to_string(),
            circle: circle.map(|s| s.to_string()),
            author_pubkey: None,
            media_type: None,
            days: None,
            limit,
        },
    )
}

/// 進階貼文檢索與篩選：支援關鍵字（FTS5/LIKE）、指定作者、媒體類型（相片／影片）與最近天數過濾。
pub fn search_filtered_feed(
    store: &LocalStore,
    ephemeral: &EphemeralStore,
    own_pubkey: &str,
    search: &SearchOptions,
) -> Result<FeedResult> {
    let q = search.query.trim();
    let has_filter = search
        .author_pubkey
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || search
            .media_type
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        || search.days.is_some_and(|d| d > 0);

    if q.is_empty() && !has_filter {
        return Ok(FeedResult {
            items: Vec::new(),
            filtered_out_count: 0,
            rules_active: false,
        });
    }

    let limit = if search.limit == 0 { 100 } else { search.limit };
    let settings = store.get_settings()?;
    let peers = store.list_peers()?;
    let peer_map: HashMap<String, Peer> = peers
        .into_iter()
        .map(|p| (p.peer_pubkey.clone(), p))
        .collect();

    let mut merged: HashMap<String, Post> = HashMap::new();
    let persisted_candidates = if q.is_empty() {
        store.list_persisted_posts(settings.cache_peer_posts, 500)?
    } else {
        store.search_persisted_posts(q, settings.cache_peer_posts, limit)?
    };
    for post in persisted_candidates {
        if post.author_pubkey == own_pubkey {
            merged.insert(post.post_id.clone(), post);
        } else if let Some(peer) = peer_map.get(&post.author_pubkey) {
            if peer.is_allowed
                && peer.relationship == RelationshipStatus::Accepted
                && !store.is_post_tombstoned(&post.post_id)?
            {
                merged.insert(post.post_id.clone(), post);
            }
        }
    }

    let q_lower = q.to_lowercase();
    for (pk, state) in &ephemeral.peers {
        if !peer_map
            .get(pk)
            .is_some_and(|p| p.is_allowed && p.relationship == RelationshipStatus::Accepted)
        {
            continue;
        }
        for post in state.posts.values() {
            let hit = if q_lower.is_empty() {
                true
            } else {
                let text_hit = post.content_text.to_lowercase().contains(&q_lower);
                let link_hit = post.links.iter().any(|l| {
                    l.title.to_lowercase().contains(&q_lower)
                        || l.url.to_lowercase().contains(&q_lower)
                });
                text_hit || link_hit
            };
            if hit && !store.is_post_tombstoned(&post.post_id)? {
                let replace = merged
                    .get(&post.post_id)
                    .is_none_or(|prev| post.updated_at >= prev.updated_at);
                if replace {
                    merged.insert(post.post_id.clone(), post.clone());
                }
            }
        }
    }

    // 套用媒體類型與最近 N 天條件篩選
    let media_filter = search
        .media_type
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s != "all");
    let min_created_at = search
        .days
        .filter(|d| *d > 0)
        .map(|d| Utc::now().timestamp() - d * 86_400);
    let author_filter = search
        .author_pubkey
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let filtered_posts: Vec<Post> = merged
        .into_values()
        .filter(|post| {
            if let Some(ref target_author) = author_filter {
                if post.author_pubkey != *target_author {
                    return false;
                }
            }
            if let Some(min_ts) = min_created_at {
                if post.created_at < min_ts {
                    return false;
                }
            }
            if let Some(ref mf) = media_filter {
                let match_media = match mf.as_str() {
                    "image" => post.media.iter().any(|m| m.media_type == "image"),
                    "video" => post.media.iter().any(|m| m.media_type == "video"),
                    "media" => !post.media.is_empty(),
                    _ => true,
                };
                if !match_media {
                    return false;
                }
            }
            true
        })
        .collect();

    let persisted_comments = store.list_persisted_comments_grouped()?;
    let persisted_reactions = store.list_persisted_reactions_grouped()?;
    let reach_counts = store.list_own_post_reach_counts(own_pubkey)?;

    let opts = FeedQueryOptions {
        circle: search.circle.clone(),
        include_self: true,
        bypass_rules: true,
        limit,
        author_pubkey: author_filter,
    };

    assemble_feed_result(
        filtered_posts,
        &peer_map,
        ephemeral,
        &persisted_comments,
        &persisted_reactions,
        &reach_counts,
        &[],
        own_pubkey,
        &opts,
    )
}

/// 合併指定目標（貼文 ID 或 `comment:<id>`）的表情，每人僅保留最新一筆啟用中的心情圖示。
pub(crate) fn merge_single_reactions_for_target(
    target_id: &str,
    persisted_reactions: &HashMap<String, Vec<Reaction>>,
    ephemeral: &EphemeralStore,
) -> Vec<Reaction> {
    let mut by_author: HashMap<String, Reaction> = HashMap::new();
    if let Some(rs) = persisted_reactions.get(target_id) {
        for r in rs {
            let replace = by_author
                .get(&r.author_pubkey)
                .is_none_or(|prev| r.updated_at >= prev.updated_at);
            if replace {
                by_author.insert(r.author_pubkey.clone(), r.clone());
            }
        }
    }
    for r in ephemeral.global_reactions.values() {
        if r.post_id == target_id {
            let replace = by_author
                .get(&r.author_pubkey)
                .is_none_or(|prev| r.updated_at >= prev.updated_at);
            if replace {
                by_author.insert(r.author_pubkey.clone(), r.clone());
            }
        }
    }
    let mut list: Vec<Reaction> = by_author
        .into_values()
        .filter(|r| r.active)
        .collect();
    list.sort_by_key(|r| r.updated_at);
    list
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn assemble_feed_result(
    candidates: Vec<Post>,
    peer_map: &HashMap<String, Peer>,
    ephemeral: &EphemeralStore,
    persisted_comments: &HashMap<String, Vec<Comment>>,
    persisted_reactions: &HashMap<String, Vec<Reaction>>,
    reach_counts: &HashMap<String, usize>,
    rules: &[FilterRule],
    own_pubkey: &str,
    opts: &FeedQueryOptions,
) -> Result<FeedResult> {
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
    let pin_patterns: Vec<String> = active_rules
        .iter()
        .filter(|r| r.rule_type == "pin_keyword")
        .map(|r| r.pattern.to_lowercase())
        .collect();

    let mut filtered_out_count = 0usize;
    let mut items: Vec<FeedItem> = Vec::new();

    let target_author = opts
        .author_pubkey
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    for post in candidates {
        if let Some(ref target_pk) = target_author {
            if post.author_pubkey != *target_pk {
                continue;
            }
        }
        let is_self = post.author_pubkey == own_pubkey;
        let peer_opt = peer_map.get(&post.author_pubkey);
        if !is_self {
            let Some(peer) = peer_opt else {
                continue;
            };
            if !peer.is_allowed || peer.relationship != RelationshipStatus::Accepted {
                continue;
            }
        }

        // 分圈視角過濾（若指定特定作者公鑰則顯示該作者完整貼文）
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
                    }
                }
                _ => {}
            }
        }

        // 透明本機規則篩選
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

        let pinned_by_rule = if opts.bypass_rules {
            None
        } else {
            let content_lower = post.content_text.to_lowercase();
            pin_patterns
                .iter()
                .find(|pat| content_lower.contains(pat.as_str()))
                .cloned()
        };

        // 合併留言（持久化 + 記憶體去重並保留較新編輯版本）
        let mut comment_map: HashMap<String, Comment> = HashMap::new();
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
        let mut comments: Vec<Comment> = comment_map.into_values().collect();
        comments.sort_by_key(|c| c.created_at);

        // 合併貼文與留言表情（每人對同一貼文／留言僅保留最新一筆表情）
        let reactions =
            merge_single_reactions_for_target(&post.post_id, persisted_reactions, ephemeral);
        let mut comment_reactions: HashMap<String, Vec<Reaction>> = HashMap::new();
        for c in &comments {
            let target_id = format!("comment:{}", c.comment_id);
            let cr = merge_single_reactions_for_target(&target_id, persisted_reactions, ephemeral);
            if !cr.is_empty() {
                comment_reactions.insert(c.comment_id.clone(), cr);
            }
        }
        let reach_count = if is_self {
            Some(reach_counts.get(&post.post_id).copied().unwrap_or(0))
        } else {
            None
        };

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
            pinned_by_rule,
            author_online,
            author_circles,
            display_author_name,
            recommendation_score: None,
            recommendation_reasons: Vec::new(),
            is_public_discovery: false,
            reach_count,
            comment_reactions,
        });
    }

    // 嚴格時間軸排序；若有使用者明確設定的 pin_keyword，置頂項仍嚴格按 created_at DESC 排列
    items.sort_by(|a, b| {
        let a_pin = a.pinned_by_rule.is_some();
        let b_pin = b.pinned_by_rule.is_some();
        b_pin
            .cmp(&a_pin)
            .then_with(|| b.post.created_at.cmp(&a.post.created_at))
    });

    if opts.limit > 0 && items.len() > opts.limit {
        items.truncate(opts.limit);
    }

    let _dedup_check: HashSet<&str> = items.iter().map(|i| i.post.post_id.as_str()).collect();

    Ok(FeedResult {
        items,
        filtered_out_count,
        rules_active: !active_rules.is_empty(),
    })
}
