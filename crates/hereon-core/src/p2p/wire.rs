use crate::error::{HereonError, Result};
use crate::models::{
    Comment, CommentTombstone, DirectMessage, DmTombstone, FriendSuggestionItem, PeerTicket, Post,
    PostTombstone, ProfileDetails, Reaction, SignedFriendAccept, SignedFriendRequest,
    SignedViewReceipt,
};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{EndpointAddr, PublicKey, RelayUrl, TransportAddr};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::str::FromStr;
use tokio::time::{Duration, timeout};
/// Hereon 自訂 QUIC ALPN 協定識別碼。
pub const HEREON_ALPN: &[u8] = b"hereon/sync/1";

/// 單筆 JSON 控制封包上限（4 MiB）。
pub(super) const MAX_CONTROL_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// 單筆二進位媒體傳輸上限（256 MiB，支援行動端高畫質影片）。
pub(super) const MAX_MEDIA_FRAME_BYTES: usize = 256 * 1024 * 1024;

/// 點對點連線建立與傳輸逾時設定。
pub(super) const IO_TIMEOUT: Duration = Duration::from_secs(12);

/// 主動撥號好友邀請／同意確認的快速逾時設定。
pub(super) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// P2P 線路封包格式。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WireMessage {
    /// 握手宣告。
    Hello {
        pubkey: String,
        display_name: String,
        protocol_version: u8,
    },
    /// 類 FB 主動發送好友邀請（未成為正式好友前僅允許此類邀請封包）。
    FriendRequest {
        request: SignedFriendRequest,
    },
    /// 收到好友邀請之即時回覆。
    FriendRequestAck {
        status: String,
        acceptor_ticket: Option<PeerTicket>,
    },
    /// 同意好友邀請確認通知。
    FriendAccept {
        accept: SignedFriendAccept,
    },
    /// 同意好友邀請確認回覆。
    FriendAcceptAck {
        accepted: bool,
    },
    /// 向好友請求同步最新貼文與互動資料。
    SyncRequest {
        since_ts: Option<i64>,
        limit: usize,
    },
    /// 同步回應：包含發送端自己的貼文、相關互動、刪文／刪留言墓碑、公開貼文與跨網好友推薦。
    SyncResponse {
        posts: Vec<Post>,
        comments: Vec<Comment>,
        reactions: Vec<Reaction>,
        tombstones: Vec<PostTombstone>,
        #[serde(default)]
        comment_tombstones: Vec<CommentTombstone>,
        #[serde(default)]
        public_posts: Vec<Post>,
        #[serde(default)]
        friend_suggestions: Vec<FriendSuggestionItem>,
        #[serde(default)]
        sender_profile: Option<ProfileDetails>,
        #[serde(default)]
        direct_messages: Vec<DirectMessage>,
        #[serde(default)]
        dm_tombstones: Vec<DmTombstone>,
    },
    /// 即時推送更新後的公開個人基本資料（「關於我」已公開欄位與頭像／封面）。
    PushProfile {
        pubkey: String,
        display_name: String,
        profile: ProfileDetails,
    },
    /// 即時推送一對一加密私訊。
    PushDirectMessage {
        message: DirectMessage,
    },
    /// 即時推送發送方收回刪除之私訊墓碑。
    PushDirectMessageTombstone {
        tombstone: DmTombstone,
    },
    /// 即時回報對方已讀私訊對話時間戳記。
    PushDirectMessageRead {
        reader_pubkey: String,
        up_to_ts: i64,
    },
    /// 即時推送新發佈或編輯後的貼文。
    PushPost {
        post: Post,
    },
    /// 即時推送簽章刪文墓碑。
    PushTombstone {
        tombstone: PostTombstone,
    },
    /// 即時推送新發佈、富媒體或編輯後的留言。
    PushComment {
        comment: Comment,
    },
    /// 即時推送簽章刪除留言墓碑。
    PushCommentTombstone {
        tombstone: CommentTombstone,
    },
    /// 即時推送簽章表情回饋。
    PushReaction {
        reaction: Reaction,
    },
    /// 即時回報貼文已讀觸及回執給原作者。
    PushViewReceipt {
        receipt: SignedViewReceipt,
    },
    /// 依 `media_id` 請求下載相片或影片原始二進位資料。
    MediaRequest {
        media_id: String,
    },
    /// 媒體回應標頭；若 `found == true`，緊接傳輸原始二進位串流。
    MediaResponse {
        media_id: String,
        mime_type: String,
        file_hash: String,
        found: bool,
    },
    /// 連線保活心跳。
    Ping {
        ts: i64,
    },
    Pong {
        ts: i64,
    },
    /// 協定錯誤訊息。
    Error {
        message: String,
    },
}

/// 推播給前端 UI（SSE）與測試觀察的節點即時事件。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum NodeEvent {
    PeerOnline {
        peer_pubkey: String,
        transport: String,
    },
    PeerOffline {
        peer_pubkey: String,
        cleared_ephemeral: bool,
    },
    FriendRequestReceived {
        from_pubkey: String,
        from_name: String,
        message: String,
    },
    FriendRequestAccepted {
        peer_pubkey: String,
        display_name: String,
    },
    NearbyPeersUpdated,
    FeedUpdated {
        reason: String,
    },
    MediaReady {
        media_id: String,
    },
    DirectMessageReceived {
        from_pubkey: String,
        from_name: String,
        preview: String,
        msg_id: String,
    },
    DirectMessageRead {
        peer_pubkey: String,
        up_to_ts: i64,
    },
    DirectMessageDeleted {
        peer_pubkey: String,
        msg_id: String,
    },
    /// 供行動端背景推播系統通知的統一事件。
    Notification {
        kind: String,
        title: String,
        body: String,
        route: String,
    },
}

pub(super) fn build_endpoint_addr(
    peer_pubkey: &str,
    ticket_json: Option<&str>,
) -> Result<EndpointAddr> {
    let raw_pk = hex::decode(peer_pubkey)
        .map_err(|e| HereonError::InvalidInput(format!("無效公鑰 Hex：{e}")))?;
    let pk_arr: [u8; 32] = raw_pk
        .try_into()
        .map_err(|_| HereonError::InvalidInput("公鑰必須為 32 位元組".to_string()))?;
    let endpoint_id = PublicKey::from_bytes(&pk_arr)
        .map_err(|e| HereonError::InvalidInput(format!("無效的 iroh EndpointId：{e}")))?;

    let mut addrs: Vec<TransportAddr> = Vec::new();
    if let Some(json) = ticket_json
        && let Ok(ticket) = serde_json::from_str::<PeerTicket>(json)
    {
        for s in ticket.direct_addrs {
            if let Ok(sock) = SocketAddr::from_str(&s) {
                addrs.push(TransportAddr::Ip(sock));
            }
        }
        if let Some(relay) = ticket.relay_url
            && let Ok(url) = RelayUrl::from_str(&relay)
        {
            addrs.push(TransportAddr::Relay(url));
        }
    }

    Ok(EndpointAddr::from_parts(endpoint_id, addrs))
}

pub(super) fn detect_transport(conn: &Connection) -> String {
    let paths = conn.paths();
    if paths.iter().any(|p| p.is_ip() && p.is_selected()) || paths.iter().any(|p| p.is_ip()) {
        "direct".to_string()
    } else if paths.iter().any(|p| p.is_relay()) {
        "relay".to_string()
    } else {
        "direct".to_string()
    }
}

pub(super) async fn write_wire_message(send: &mut SendStream, msg: &WireMessage) -> Result<()> {
    let json = serde_json::to_vec(msg)?;
    if json.len() > MAX_CONTROL_FRAME_BYTES {
        return Err(HereonError::P2p("控制封包超過大小上限".to_string()));
    }
    let len = (json.len() as u32).to_be_bytes();
    timeout(IO_TIMEOUT, async {
        send.write_all(&len).await?;
        send.write_all(&json).await?;
        Ok::<_, iroh::endpoint::WriteError>(())
    })
    .await
    .map_err(|_| HereonError::P2p("寫入 P2P 封包逾時".to_string()))?
    .map_err(|e| HereonError::P2p(format!("寫入 P2P 封包失敗：{e}")))?;
    Ok(())
}

pub(super) async fn read_wire_message(recv: &mut RecvStream) -> Result<WireMessage> {
    let mut len_buf = [0u8; 4];
    timeout(IO_TIMEOUT, recv.read_exact(&mut len_buf))
        .await
        .map_err(|_| HereonError::P2p("讀取封包長度逾時".to_string()))?
        .map_err(|e| HereonError::P2p(format!("讀取封包長度失敗：{e}")))?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_CONTROL_FRAME_BYTES {
        return Err(HereonError::P2p(format!("非法的封包長度：{len}")));
    }
    let mut buf = vec![0u8; len];
    timeout(IO_TIMEOUT, recv.read_exact(&mut buf))
        .await
        .map_err(|_| HereonError::P2p("讀取封包主體逾時".to_string()))?
        .map_err(|e| HereonError::P2p(format!("讀取封包主體失敗：{e}")))?;
    Ok(serde_json::from_slice(&buf)?)
}

pub(super) async fn write_binary_payload(send: &mut SendStream, data: &[u8]) -> Result<()> {
    if data.len() > MAX_MEDIA_FRAME_BYTES {
        return Err(HereonError::P2p("媒體檔案超過 64 MiB 傳輸上限".to_string()));
    }
    let len = (data.len() as u64).to_be_bytes();
    timeout(Duration::from_secs(60), async {
        send.write_all(&len).await?;
        send.write_all(data).await?;
        Ok::<_, iroh::endpoint::WriteError>(())
    })
    .await
    .map_err(|_| HereonError::P2p("寫入媒體二進位資料逾時".to_string()))?
    .map_err(|e| HereonError::P2p(format!("寫入媒體二進位資料失敗：{e}")))?;
    Ok(())
}

pub(super) async fn read_binary_payload(recv: &mut RecvStream) -> Result<Vec<u8>> {
    let mut len_buf = [0u8; 8];
    timeout(IO_TIMEOUT, recv.read_exact(&mut len_buf))
        .await
        .map_err(|_| HereonError::P2p("讀取媒體長度逾時".to_string()))?
        .map_err(|e| HereonError::P2p(format!("讀取媒體長度失敗：{e}")))?;
    let len = u64::from_be_bytes(len_buf) as usize;
    if len > MAX_MEDIA_FRAME_BYTES {
        return Err(HereonError::P2p("媒體二進位資料超過上限".to_string()));
    }
    let mut buf = vec![0u8; len];
    timeout(Duration::from_secs(60), recv.read_exact(&mut buf))
        .await
        .map_err(|_| HereonError::P2p("讀取媒體二進位資料逾時".to_string()))?
        .map_err(|e| HereonError::P2p(format!("讀取媒體二進位資料失敗：{e}")))?;
    Ok(buf)
}
