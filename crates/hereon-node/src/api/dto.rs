use hereon_core::{
    AppSettings, FriendRequestDelivery, IdentityInfo, LinkItem, PeerConnectionStatus,
    ProfileDetails, RecoveryStatus,
};
use serde::{Deserialize, Serialize};
#[derive(Serialize)]
pub struct NodeStatusResponse {
    pub has_identity: bool,
    pub unlocked: bool,
    pub identity: Option<IdentityInfo>,
    pub settings: AppSettings,
    pub lan_url: Option<String>,
    pub direct_only: bool,
    pub recovery: RecoveryStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery_key: Option<String>,
    pub app_version: String,
}

#[derive(Serialize)]
pub struct PeerWithStatusDto {
    pub peer: hereon_core::Peer,
    pub status: PeerConnectionStatus,
}

#[derive(Deserialize)]
pub struct InitIdentityRequest {
    pub display_name: String,
    pub password: String,
    #[serde(default)]
    pub password_hint: Option<String>,
    #[serde(default)]
    pub security_question: Option<String>,
    #[serde(default)]
    pub security_answer: Option<String>,
}

#[derive(Deserialize)]
pub struct UnlockIdentityRequest {
    pub password: String,
}

#[derive(Deserialize)]
pub struct UpdateProfileRequest {
    pub display_name: String,
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub profile: Option<ProfileDetails>,
}

#[derive(Deserialize)]
pub struct FeedQuery {
    pub mode: Option<String>,
    pub circle: Option<String>,
    pub include_self: Option<bool>,
    pub bypass_rules: Option<bool>,
    pub limit: Option<usize>,
    pub author_pubkey: Option<String>,
}

#[derive(Deserialize)]
pub struct VerifyPasswordRequest {
    pub password: String,
}

#[derive(Deserialize)]
pub struct ChangePasswordRequest {
    pub old_password: String,
    pub new_password: String,
}

#[derive(Deserialize)]
pub struct RegenerateRecoveryKeyRequest {
    pub current_password: String,
}

#[derive(Deserialize)]
pub struct UpdateRecoveryOptionsRequest {
    pub current_password: String,
    #[serde(default)]
    pub password_hint: Option<String>,
    #[serde(default)]
    pub security_question: Option<String>,
    #[serde(default)]
    pub security_answer: Option<String>,
    #[serde(default)]
    pub clear_security_question: bool,
}

#[derive(Deserialize)]
pub struct RecoverPasswordRequest {
    pub method: String,
    pub secret: String,
    pub new_password: String,
}

#[derive(Deserialize)]
pub struct ResetIdentityRequest {
    pub confirm: String,
}

#[derive(Deserialize)]
pub struct SendDmRequest {
    pub content_text: String,
    #[serde(default)]
    pub links: Option<Vec<LinkItem>>,
}

#[derive(Deserialize)]
pub struct AddInterestRequest {
    pub keyword: String,
    pub weight: Option<f64>,
}

#[derive(Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    pub q: Option<String>,
    pub circle: Option<String>,
    pub author_pubkey: Option<String>,
    pub media_type: Option<String>,
    pub days: Option<i64>,
    pub limit: Option<usize>,
}

#[derive(Deserialize)]
pub struct AddPeerRequest {
    pub ticket: String,
    pub alias: Option<String>,
    pub circles: Option<Vec<String>>,
    pub message: Option<String>,
}

#[derive(Deserialize)]
pub struct AcceptFriendRequestDto {
    pub alias: Option<String>,
    pub circles: Option<Vec<String>>,
}

#[derive(Serialize)]
pub struct FriendRequestResultDto {
    pub peer: hereon_core::Peer,
    pub status: PeerConnectionStatus,
    pub delivery_status: FriendRequestDelivery,
    pub message: String,
}

#[derive(Deserialize)]
pub struct UpdatePeerRequest {
    pub alias: Option<String>,
    pub circles: Option<Vec<String>>,
    pub is_allowed: Option<bool>,
}

#[derive(Deserialize)]
pub struct CreateCircleRequest {
    pub name: String,
    pub color: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateFilterRequest {
    pub rule_type: String,
    pub pattern: String,
}

#[derive(Deserialize)]
pub struct CreateCommentRequest {
    pub content_text: String,
    #[serde(default)]
    pub links: Option<Vec<LinkItem>>,
}

#[derive(Deserialize)]
pub struct EditPostRequest {
    pub content_text: String,
    pub visibility: Option<String>,
}

#[derive(Deserialize)]
pub struct EditCommentRequest {
    pub content_text: String,
}

#[derive(Deserialize)]
pub struct ToggleReactionRequest {
    pub emoji: String,
}

#[derive(Deserialize)]
pub struct BackupExportRequest {
    pub password: String,
}

#[derive(Serialize)]
pub struct TicketResponse {
    pub ticket: String,
    pub pubkey: String,
    pub display_name: String,
    pub relay_url: Option<String>,
    pub direct_addrs: Vec<String>,
    pub qr_svg: String,
}

#[derive(Serialize)]
pub struct LanQrResponse {
    pub lan_url: Option<String>,
    pub pair_token: String,
    pub qr_svg: Option<String>,
}
