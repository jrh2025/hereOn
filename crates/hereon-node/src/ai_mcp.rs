//! Hereon AI 助手操作介面：同時提供標準 MCP（JSON-RPC 2.0 HTTP）與 REST Tool API。
//!
//! 讓外部 AI 代理（Claude、Cursor、Antigravity、Gemini 或手機端 AI 助手）能在使用者授權下，
//! 代為讀取推薦動態、搜尋貼文、發佈圖文、回覆留言、按讚、加好友與調整興趣喜好。

use crate::api::{ApiError, ApiResult, AppState, extract_invite_token_from_text, require_unlocked};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use chrono::Utc;
use hereon_core::{
    FeedQueryOptions, FriendRequestDelivery, InteractionSignal, LinkItem, NodeEvent, PeerTicket,
    RelationshipStatus, build_chronological_feed, build_recommended_feed, get_recommender_profile,
    search_unified_feed,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

const MAX_AI_LOGS: usize = 30;

/// AI 助手執行過的操作透明紀錄（供使用者於設定頁檢視）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiActionLog {
    pub id: String,
    pub timestamp: i64,
    pub tool: String,
    pub summary: String,
    pub success: bool,
}

/// 單一 AI 工具定義（相容 MCP / OpenAI / Gemini Tool Schema）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Deserialize)]
pub struct AiCallRequest {
    pub tool: String,
    #[serde(default)]
    pub arguments: Value,
}

/// 列出所有支援由 AI 操作的 11 項 Hereon 工具清單。
pub fn list_ai_tools_definitions() -> Vec<AiToolDefinition> {
    vec![
        AiToolDefinition {
            name: "hereon_get_overview".to_string(),
            description: "取得目前使用者基本資訊、在線好友人數、待處理好友邀請數與推薦模式設定。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        AiToolDefinition {
            name: "hereon_get_feed".to_string(),
            description: "讀取個人動態牆（支援為你推薦 recommended 與最新動態 chronological 模式）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["recommended", "chronological"], "description": "排序模式，預設 recommended" },
                    "circle": { "type": "string", "description": "好友分類名稱，或 __self__ 查看自己貼文，省略為全部" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "回傳筆數，預設 15" }
                }
            }),
        },
        AiToolDefinition {
            name: "hereon_search_posts".to_string(),
            description: "依關鍵字搜尋自己與在線／已保存好友的貼文與連結。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "搜尋關鍵字" }
                },
                "required": ["query"]
            }),
        },
        AiToolDefinition {
            name: "hereon_create_post".to_string(),
            description: "以使用者名義發佈新貼文，可選擇只給好友看（friends）或公開分享給朋友的朋友（public）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "content_text": { "type": "string", "description": "貼文文字內容（可包含 #話題標籤）" },
                    "visibility": { "type": "string", "enum": ["friends", "public"], "description": "預設 friends" },
                    "links": {
                        "type": "array",
                        "description": "選填超連結清單",
                        "items": {
                            "type": "object",
                            "properties": {
                                "url": { "type": "string" },
                                "title": { "type": "string" }
                            },
                            "required": ["url"]
                        }
                    }
                },
                "required": ["content_text"]
            }),
        },
        AiToolDefinition {
            name: "hereon_like_post".to_string(),
            description: "對指定貼文點讚或送出表情符號回應。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "post_id": { "type": "string", "description": "貼文 ID" },
                    "emoji": { "type": "string", "description": "表情符號，預設 ❤️" }
                },
                "required": ["post_id"]
            }),
        },
        AiToolDefinition {
            name: "hereon_comment_post".to_string(),
            description: "在指定貼文底下留下友善回覆留言。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "post_id": { "type": "string", "description": "貼文 ID" },
                    "content_text": { "type": "string", "description": "留言內容" }
                },
                "required": ["post_id", "content_text"]
            }),
        },
        AiToolDefinition {
            name: "hereon_list_friends".to_string(),
            description: "列出目前好友名單、收到的待確認邀請、已送出邀請，以及跨網路「可能認識的人」推薦清單。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        AiToolDefinition {
            name: "hereon_get_my_invite".to_string(),
            description: "取得我的個人專屬邀請碼與可直接分享點擊的好友連結。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        AiToolDefinition {
            name: "hereon_send_friend_request".to_string(),
            description: "透過對方的邀請碼、hereon://add 連結或整段 LINE 邀請文字送出好友邀請。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "invite_code": { "type": "string", "description": "對方的邀請碼、連結或整段分享訊息" },
                    "alias": { "type": "string", "description": "選填好友暱稱" },
                    "message": { "type": "string", "description": "選填招呼語" },
                    "circles": { "type": "array", "items": { "type": "string" }, "description": "選填歸類群組，預設 ['摯友']" }
                },
                "required": ["invite_code"]
            }),
        },
        AiToolDefinition {
            name: "hereon_accept_friend_request".to_string(),
            description: "確認接受別人傳來的好友邀請。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "pubkey": { "type": "string", "description": "對方的帳號識別碼（pubkey）" },
                    "alias": { "type": "string", "description": "選填暱稱" },
                    "circles": { "type": "array", "items": { "type": "string" }, "description": "選填好友群組" }
                },
                "required": ["pubkey"]
            }),
        },
        AiToolDefinition {
            name: "hereon_manage_interests".to_string(),
            description: "查看、新增或移除我的推薦興趣主題，或設定內容偏好（影音/相片/文字/均衡）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "add", "remove", "set_media"], "description": "操作類型" },
                    "keyword": { "type": "string", "description": "當 action 為 add 或 remove 時的主題關鍵字" },
                    "preferred_media": { "type": "string", "enum": ["balanced", "video", "image", "text"], "description": "當 action 為 set_media 時的內容偏好" }
                },
                "required": ["action"]
            }),
        },
    ]
}

async fn append_ai_log(state: &AppState, tool: &str, summary: String, success: bool) {
    let mut logs = state.ai_logs.write().await;
    logs.insert(
        0,
        AiActionLog {
            id: Uuid::new_v4().to_string(),
            timestamp: Utc::now().timestamp(),
            tool: tool.to_string(),
            summary,
            success,
        },
    );
    logs.truncate(MAX_AI_LOGS);
}

/// 執行單一 AI 工具並自動檢查授權、記錄透明操作紀錄。
pub async fn execute_ai_tool(
    state: &AppState,
    tool: &str,
    args: Value,
) -> std::result::Result<Value, String> {
    let (identity, sk_bytes, p2p) = require_unlocked(state)
        .await
        .map_err(|_| "帳號目前尚未解鎖，請先在 App 輸入解鎖密碼".to_string())?;
    let store = state.current_store().await;
    let settings = store
        .get_settings()
        .map_err(|e| format!("讀取設定失敗：{e}"))?;

    if !settings.ai_control_enabled {
        let msg = "使用者已於設定中關閉 AI 助手操作權限".to_string();
        append_ai_log(state, tool, msg.clone(), false).await;
        return Err(msg);
    }

    let result = dispatch_ai_tool(
        state, &identity, &sk_bytes, &p2p, &store, &settings, tool, args,
    )
    .await;
    match &result {
        Ok(val) => {
            let summary = val
                .get("summary")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| format!("已完成執行 {tool}"));
            append_ai_log(state, tool, summary, true).await;
        }
        Err(err) => {
            append_ai_log(state, tool, format!("執行失敗：{err}"), false).await;
        }
    }
    result
}

#[allow(clippy::too_many_arguments)]
async fn dispatch_ai_tool(
    state: &AppState,
    identity: &hereon_core::IdentityInfo,
    sk_bytes: &[u8; 32],
    p2p: &std::sync::Arc<hereon_core::P2pNode>,
    store: &std::sync::Arc<hereon_core::LocalStore>,
    settings: &hereon_core::AppSettings,
    tool: &str,
    args: Value,
) -> std::result::Result<Value, String> {
    match tool {
        "hereon_get_overview" => {
            let peers = store.list_peers().map_err(|e| e.to_string())?;
            let eph = state.ephemeral.read().await;
            let accepted = peers
                .iter()
                .filter(|p| p.relationship == RelationshipStatus::Accepted)
                .count();
            let incoming = peers
                .iter()
                .filter(|p| p.relationship == RelationshipStatus::IncomingPending)
                .count();
            let online = peers
                .iter()
                .filter(|p| {
                    p.relationship == RelationshipStatus::Accepted
                        && eph.peer_status(&p.peer_pubkey).online
                })
                .count();
            let suggestions = eph.list_friend_suggestions(&identity.pubkey, &peers).len();

            Ok(json!({
                "summary": format!("目前為 {}，共有 {} 位好友（{} 位在線上）、{} 個新邀請與 {} 位朋友推薦", identity.display_name, accepted, online, incoming, suggestions),
                "display_name": identity.display_name,
                "bio": identity.bio,
                "accepted_friends_count": accepted,
                "online_friends_count": online,
                "incoming_friend_requests": incoming,
                "suggested_friends_count": suggestions,
                "preferred_media": settings.preferred_media,
                "cache_peer_posts": settings.cache_peer_posts,
                "learning_enabled": settings.learning_enabled
            }))
        }
        "hereon_get_feed" => {
            let mode = args
                .get("mode")
                .and_then(|v| v.as_str())
                .unwrap_or("recommended");
            let circle = args
                .get("circle")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(15)
                .clamp(1, 50) as usize;
            let opts = FeedQueryOptions {
                circle,
                include_self: true,
                bypass_rules: false,
                limit,
                author_pubkey: None,
            };
            let eph = state.ephemeral.read().await;
            let res = if mode == "chronological" {
                build_chronological_feed(store, &eph, &identity.pubkey, &opts)
            } else {
                build_recommended_feed(store, &eph, &identity.pubkey, &opts)
            }
            .map_err(|e| e.to_string())?;

            let compact_items: Vec<Value> = res
                .items
                .iter()
                .map(|item| {
                    json!({
                        "post_id": item.post.post_id,
                        "author": item.display_author_name,
                        "content_text": item.post.content_text,
                        "visibility": item.post.visibility,
                        "created_at": item.post.created_at,
                        "media_count": item.post.media.len(),
                        "comments_count": item.comments.len(),
                        "reactions_count": item.reactions.len(),
                        "recommendation_reasons": item.recommendation_reasons,
                        "is_public_discovery": item.is_public_discovery
                    })
                })
                .collect();

            Ok(json!({
                "summary": format!("已讀取 {} 則{}動態", compact_items.len(), if mode == "chronological" { "最新" } else { "為你推薦" }),
                "mode": mode,
                "count": compact_items.len(),
                "items": compact_items
            }))
        }
        "hereon_search_posts" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if query.is_empty() {
                return Err("請提供搜尋關鍵字 query".to_string());
            }
            let _ = store.record_interaction_event(&InteractionSignal {
                post_id: String::new(),
                author_pubkey: String::new(),
                event_type: "search".to_string(),
                media_type: "text".to_string(),
                dwell_ms: 0,
                keywords: vec![query.clone()],
            });
            let eph = state.ephemeral.read().await;
            let res = search_unified_feed(store, &eph, &identity.pubkey, &query, None, 20)
                .map_err(|e| e.to_string())?;
            let compact: Vec<Value> = res
                .items
                .iter()
                .map(|i| {
                    json!({
                        "post_id": i.post.post_id,
                        "author": i.display_author_name,
                        "content_text": i.post.content_text,
                        "created_at": i.post.created_at
                    })
                })
                .collect();
            Ok(json!({
                "summary": format!("搜尋「{}」找到 {} 則貼文", query, compact.len()),
                "items": compact
            }))
        }
        "hereon_create_post" => {
            let content_text = args
                .get("content_text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if content_text.is_empty() {
                return Err("貼文內容不可為空".to_string());
            }
            let visibility = if args.get("visibility").and_then(|v| v.as_str()) == Some("public") {
                "public"
            } else {
                "friends"
            };
            let links: Vec<LinkItem> = args
                .get("links")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| {
                            let url = item.get("url").and_then(|u| u.as_str())?.trim().to_string();
                            if url.is_empty() {
                                return None;
                            }
                            let title = item
                                .get("title")
                                .and_then(|t| t.as_str())
                                .unwrap_or(&url)
                                .to_string();
                            Some(LinkItem {
                                url,
                                title,
                                description: None,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();

            let sk = hereon_core::crypto::signing_key_from_bytes(sk_bytes);
            let post = store
                .create_local_post_with_visibility(
                    &sk,
                    &identity.display_name,
                    None,
                    &content_text,
                    links,
                    vec![],
                    visibility,
                )
                .map_err(|e| e.to_string())?;
            p2p.broadcast_post(&post).await;
            let _ = state.event_tx.send(NodeEvent::FeedUpdated {
                reason: "ai_create_post".to_string(),
            });

            Ok(json!({
                "summary": format!("已代為發佈{}貼文", if visibility == "public" { "公開探索" } else { "好友" }),
                "post_id": post.post_id,
                "visibility": post.visibility
            }))
        }
        "hereon_like_post" => {
            let post_id = args
                .get("post_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "缺少 post_id".to_string())?;
            let emoji = args
                .get("emoji")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("❤️");
            let sk = hereon_core::crypto::signing_key_from_bytes(sk_bytes);
            let reaction = store
                .toggle_local_reaction(&sk, post_id, emoji)
                .map_err(|e| e.to_string())?;
            state
                .ephemeral
                .write()
                .await
                .insert_reaction(reaction.clone());
            p2p.broadcast_reaction(&reaction).await;
            let _ = state.event_tx.send(NodeEvent::FeedUpdated {
                reason: "ai_reaction".to_string(),
            });
            Ok(json!({
                "summary": format!("已對貼文送出 {emoji}"),
                "post_id": post_id,
                "emoji": emoji,
                "active": reaction.active
            }))
        }
        "hereon_comment_post" => {
            let post_id = args
                .get("post_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "缺少 post_id".to_string())?;
            let content_text = args
                .get("content_text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if content_text.is_empty() {
                return Err("留言內容不可為空".to_string());
            }
            let sk = hereon_core::crypto::signing_key_from_bytes(sk_bytes);
            let comment = store
                .create_local_comment(&sk, &identity.display_name, post_id, content_text)
                .map_err(|e| e.to_string())?;
            state
                .ephemeral
                .write()
                .await
                .insert_comment(comment.clone());
            p2p.broadcast_comment(&comment).await;
            let _ = state.event_tx.send(NodeEvent::FeedUpdated {
                reason: "ai_comment".to_string(),
            });
            Ok(json!({
                "summary": "已在貼文留下回覆",
                "comment_id": comment.comment_id,
                "post_id": post_id
            }))
        }
        "hereon_list_friends" => {
            let peers = store.list_peers().map_err(|e| e.to_string())?;
            let eph = state.ephemeral.read().await;
            let suggestions = eph.list_friend_suggestions(&identity.pubkey, &peers);
            let friends: Vec<Value> = peers
                .iter()
                .map(|p| {
                    let st = eph.peer_status(&p.peer_pubkey);
                    json!({
                        "pubkey": p.peer_pubkey,
                        "alias": p.alias,
                        "relationship": p.relationship,
                        "online": st.online,
                        "circles": p.circles,
                        "request_message": p.request_message
                    })
                })
                .collect();
            Ok(json!({
                "summary": format!("讀取了 {} 筆好友關係與 {} 位跨網推薦朋友", friends.len(), suggestions.len()),
                "peers": friends,
                "suggestions": suggestions
            }))
        }
        "hereon_get_my_invite" => {
            let ticket = p2p.my_ticket().map_err(|e| e.to_string())?;
            let encoded = ticket.encode_ticket().map_err(|e| e.to_string())?;
            let deep_link = format!("hereon://add?ticket={encoded}");
            Ok(json!({
                "summary": "已取得你的個人邀請碼與分享連結",
                "display_name": identity.display_name,
                "pubkey": identity.pubkey,
                "invite_code": encoded,
                "invite_link": deep_link
            }))
        }
        "hereon_send_friend_request" => {
            let raw = args
                .get("invite_code")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let cleaned = extract_invite_token_from_text(raw);
            let ticket = PeerTicket::decode_ticket(&cleaned).map_err(|e| e.to_string())?;
            if ticket.pubkey == identity.pubkey {
                return Err("不能向自己送出好友邀請".to_string());
            }
            let alias = args.get("alias").and_then(|v| v.as_str());
            let msg = args.get("message").and_then(|v| v.as_str()).unwrap_or("");
            let circles: Vec<String> = args
                .get("circles")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .filter(|v: &Vec<String>| !v.is_empty())
                .unwrap_or_else(|| vec!["摯友".to_string()]);

            let delivery = p2p
                .send_friend_request(&ticket, alias, &circles, msg)
                .await
                .map_err(|e| e.to_string())?;
            let desc = match delivery {
                FriendRequestDelivery::Delivered => "已送出好友邀請，等待對方確認",
                FriendRequestDelivery::AutoAccepted => "對方也邀請過你，已立即成為好友！",
                FriendRequestDelivery::QueuedOffline => {
                    "對方目前不在線，已保留邀請並會在對方上線時自動送出"
                }
            };
            Ok(json!({
                "summary": desc,
                "pubkey": ticket.pubkey,
                "delivery_status": delivery
            }))
        }
        "hereon_accept_friend_request" => {
            let pubkey = args
                .get("pubkey")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "缺少對方 pubkey".to_string())?;
            let alias = args.get("alias").and_then(|v| v.as_str());
            let circles: Option<Vec<String>> =
                args.get("circles").and_then(|v| v.as_array()).map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                });
            let status = p2p
                .accept_friend_request(pubkey, alias, circles.as_deref())
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({
                "summary": "已同意對方的好友邀請",
                "pubkey": pubkey,
                "online": status.online
            }))
        }
        "hereon_manage_interests" => {
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("list");
            match action {
                "add" => {
                    let kw = args
                        .get("keyword")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    if kw.is_empty() {
                        return Err("請提供要新增的興趣關鍵字".to_string());
                    }
                    store
                        .upsert_user_interest(kw, 2.5, "manual")
                        .map_err(|e| e.to_string())?;
                    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
                        reason: "ai_interest_add".to_string(),
                    });
                    Ok(json!({
                        "summary": format!("已將「{kw}」加入你的推薦興趣"),
                        "keyword": kw
                    }))
                }
                "remove" => {
                    let kw = args
                        .get("keyword")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    store.delete_user_interest(kw).map_err(|e| e.to_string())?;
                    Ok(json!({
                        "summary": format!("已移除興趣關鍵字「{kw}」"),
                        "keyword": kw
                    }))
                }
                "set_media" => {
                    let pm = args
                        .get("preferred_media")
                        .and_then(|v| v.as_str())
                        .unwrap_or("balanced");
                    let mut next = settings.clone();
                    next.preferred_media = match pm {
                        "video" | "image" | "text" => pm.to_string(),
                        _ => "balanced".to_string(),
                    };
                    store.update_settings(&next).map_err(|e| e.to_string())?;
                    Ok(json!({
                        "summary": format!("已調整內容偏好為 {}", next.preferred_media),
                        "preferred_media": next.preferred_media
                    }))
                }
                _ => {
                    let profile = get_recommender_profile(store).map_err(|e| e.to_string())?;
                    Ok(json!({
                        "summary": format!("目前已設定 {} 個興趣主題", profile.interests.len()),
                        "profile": profile
                    }))
                }
            }
        }
        _ => Err(format!("不支援的工具名稱：{tool}")),
    }
}

/// `GET /api/ai/config`：回傳 AI 操控設定、MCP 端點範例與最近操作紀錄。
pub async fn get_ai_config(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let settings = store.get_settings()?;
    let logs = state.ai_logs.read().await.clone();

    let base_url = format!("http://127.0.0.1:{}", state.port);
    let mcp_url = format!("{base_url}/api/ai/mcp");
    let rest_url = format!("{base_url}/api/ai/call");
    let mcp_snippet = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            "hereon": {
                "url": mcp_url,
                "headers": {
                    "Authorization": format!("Bearer {}", settings.ai_api_token)
                }
            }
        }
    }))
    .unwrap_or_default();

    Ok(Json(json!({
        "enabled": settings.ai_control_enabled,
        "mcp_url": mcp_url,
        "rest_url": rest_url,
        "tools_url": format!("{base_url}/api/ai/tools"),
        "token": settings.ai_api_token,
        "mcp_config_json": mcp_snippet,
        "logs": logs
    })))
}

/// `POST /api/ai/token/rotate`：重新產生 AI 存取金鑰。
pub async fn rotate_ai_token(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let token = store.rotate_ai_api_token()?;
    Ok(Json(json!({ "token": token })))
}

/// `GET /api/ai/tools`：回傳所有 AI 可操作工具定義與 JSON Schema。
pub async fn list_ai_tools(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let _ = require_unlocked(&state).await?;
    Ok(Json(json!({
        "tools": list_ai_tools_definitions()
    })))
}

/// `POST /api/ai/call`：直接呼叫單一 AI 工具。
pub async fn call_ai_tool(
    State(state): State<AppState>,
    Json(req): Json<AiCallRequest>,
) -> ApiResult<Json<Value>> {
    let out = execute_ai_tool(&state, req.tool.trim(), req.arguments)
        .await
        .map_err(|msg| {
            let code = if msg.contains("關閉") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            };
            ApiError(code, msg)
        })?;
    Ok(Json(json!({ "ok": true, "result": out })))
}

/// `POST /api/ai/mcp`：標準 Model Context Protocol (JSON-RPC 2.0 over HTTP) 端點。
pub async fn handle_mcp_rpc(State(state): State<AppState>, Json(req): Json<Value>) -> Json<Value> {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    match method {
        "initialize" => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "hereon-app",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        })),
        "notifications/initialized" | "ping" => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        })),
        "tools/list" => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": list_ai_tools_definitions()
            }
        })),
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match execute_ai_tool(&state, name, arguments).await {
                Ok(val) => {
                    let text = serde_json::to_string_pretty(&val).unwrap_or_default();
                    Json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": text }],
                            "isError": false
                        }
                    }))
                }
                Err(err) => Json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": err }],
                        "isError": true
                    }
                })),
            }
        }
        _ => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": format!("未知的 MCP 方法：{method}")
            }
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{UnlockedRuntime, generate_pair_token};
    use hereon_core::{EphemeralStore, LocalStore, P2pNode};
    use std::sync::Arc;
    use tempfile::TempDir;
    use tokio::sync::{RwLock, broadcast};

    async fn build_test_state() -> (TempDir, AppState) {
        let dir = TempDir::new().unwrap();
        let store = Arc::new(LocalStore::open(dir.path()).unwrap());
        let (identity, sk) = store.init_identity("小花", "test-pass-ai").unwrap();
        let ephemeral = Arc::new(RwLock::new(EphemeralStore::new()));
        let (event_tx, _) = broadcast::channel(32);
        let p2p = P2pNode::start_with_options(
            Arc::clone(&store),
            Arc::clone(&ephemeral),
            &sk,
            true,
            false,
            event_tx.clone(),
        )
        .await
        .unwrap();
        let sk_bytes = zeroize::Zeroizing::new(sk.to_bytes());
        let state = AppState {
            data_dir: dir.path().to_path_buf(),
            store: Arc::new(RwLock::new(store)),
            ephemeral,
            runtime: Arc::new(RwLock::new(Some(UnlockedRuntime {
                identity,
                signing_key_bytes: sk_bytes,
                p2p,
            }))),
            event_tx,
            pair_token: Arc::new(RwLock::new(generate_pair_token())),
            port: 17799,
            lan_enabled: false,
            force_direct_only: true,
            ai_logs: Arc::new(RwLock::new(Vec::new())),
            recovery_throttle: Arc::new(RwLock::new((0, None))),
        };
        (dir, state)
    }

    #[tokio::test]
    async fn test_mcp_tools_execution_and_permission_toggle() {
        let (_dir, state) = build_test_state().await;

        // 1. MCP initialize 與 tools/list
        let Json(init_resp) = handle_mcp_rpc(
            State(state.clone()),
            Json(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" })),
        )
        .await;
        assert_eq!(init_resp["result"]["protocolVersion"], "2024-11-05");

        let Json(list_resp) = handle_mcp_rpc(
            State(state.clone()),
            Json(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })),
        )
        .await;
        let tools = list_resp["result"]["tools"].as_array().unwrap();
        assert!(tools.len() >= 10);

        // 2. 呼叫 hereon_create_post 與 hereon_manage_interests
        let Json(post_resp) = handle_mcp_rpc(
            State(state.clone()),
            Json(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "hereon_create_post",
                    "arguments": {
                        "content_text": "週末去花蓮看海 #旅遊 #攝影",
                        "visibility": "public"
                    }
                }
            })),
        )
        .await;
        assert_eq!(post_resp["result"]["isError"], false);

        let Json(feed_resp) = handle_mcp_rpc(
            State(state.clone()),
            Json(json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "hereon_get_feed",
                    "arguments": { "mode": "recommended" }
                }
            })),
        )
        .await;
        assert_eq!(feed_resp["result"]["isError"], false);
        let feed_text = feed_resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(feed_text.contains("花蓮看海"));

        // 3. 關閉 AI 操作權限後應拒絕呼叫
        {
            let store = state.store.read().await.clone();
            let mut s = store.get_settings().unwrap();
            s.ai_control_enabled = false;
            store.update_settings(&s).unwrap();
        }
        let Json(blocked_resp) = handle_mcp_rpc(
            State(state.clone()),
            Json(json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "hereon_get_overview",
                    "arguments": {}
                }
            })),
        )
        .await;
        assert_eq!(blocked_resp["result"]["isError"], true);
        let err_text = blocked_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert!(err_text.contains("關閉"));

        // 確認操作紀錄皆有留存
        assert!(state.ai_logs.read().await.len() >= 3);

        if let Some(rt) = state.runtime.write().await.take() {
            rt.p2p.shutdown().await;
        }
    }
}
