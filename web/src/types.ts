/** HereOn 前端 API 型別與通訊封裝 */

export interface ProfileField {
  value: string;
  visible: boolean;
}

export interface ProfileDetails {
  bio: ProfileField;
  location: ProfileField;
  birthday: ProfileField;
  occupation: ProfileField;
  interests: ProfileField;
  website: ProfileField;
  contact: ProfileField;
  avatar_media_id?: string | null;
  cover_media_id?: string | null;
}

export interface DirectMessage {
  msg_id: string;
  sender_pubkey: string;
  recipient_pubkey: string;
  content_text: string;
  links: LinkItem[];
  media: MediaAsset[];
  created_at: number;
  read_at?: number | null;
  signature: string;
}

export interface ConversationSummary {
  peer_pubkey: string;
  peer_alias: string;
  online: boolean;
  avatar_media_id?: string | null;
  last_message?: DirectMessage | null;
  unread_count: number;
}

export interface IdentityInfo {
  pubkey: string;
  display_name: string;
  bio: string;
  profile?: ProfileDetails;
  created_at: number;
  updated_at: number;
}

export interface AppSettings {
  strict_ephemeral_mode: boolean;
  cache_peer_posts: boolean;
  direct_only_p2p: boolean;
  display_name: string;
  learning_enabled: boolean;
  preferred_media: 'balanced' | 'video' | 'image' | 'text' | string;
  rec_freshness_weight: number;
  rec_interest_weight: number;
  rec_media_weight: number;
  rec_affinity_weight: number;
  allow_friend_recommendations: boolean;
  ai_control_enabled: boolean;
  ai_api_token: string;
}

export interface SuggestedFriend {
  pubkey: string;
  display_name: string;
  bio: string;
  ticket_encoded: string;
  mutual_friends: string[];
  mutual_count: number;
}

export interface AiActionLog {
  id: string;
  timestamp: number;
  tool: string;
  summary: string;
  success: boolean;
}

export interface AiToolDefinition {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
}

export interface AiConfigResponse {
  enabled: boolean;
  mcp_url: string;
  rest_url: string;
  tools_url: string;
  token: string;
  mcp_config_json: string;
  logs: AiActionLog[];
}

export interface RecoveryStatus {
  has_recovery_key: boolean;
  recovery_key_created_at: number | null;
  has_security_question: boolean;
  security_question: string;
  password_hint: string;
}

export interface NodeStatus {
  has_identity: boolean;
  unlocked: boolean;
  identity: IdentityInfo | null;
  settings: AppSettings;
  lan_url: string | null;
  direct_only: boolean;
  recovery?: RecoveryStatus;
  recovery_key?: string;
  app_version?: string;
}

export interface Circle {
  name: string;
  color: string;
  sort_order: number;
}

export type RelationshipStatus =
  | 'accepted'
  | 'outgoing_pending'
  | 'incoming_pending'
  | 'blocked';

export interface Peer {
  peer_pubkey: string;
  alias: string;
  circles: string[];
  is_allowed: boolean;
  relationship: RelationshipStatus;
  request_message: string;
  request_signature?: string;
  ticket_json: string | null;
  profile?: ProfileDetails | null;
  last_connected_at: number | null;
  added_at: number;
}

export interface DiscoveredPeer {
  pubkey: string;
  display_name: string;
  bio: string;
  ticket_encoded: string;
  last_seen_at: number;
  relationship: RelationshipStatus | null;
}

export interface FriendRequestResult {
  peer: Peer;
  status: PeerConnectionStatus;
  delivery_status: 'delivered' | 'auto_accepted' | 'queued_offline';
  message: string;
}

export interface PeerConnectionStatus {
  peer_pubkey: string;
  online: boolean;
  transport: 'direct' | 'relay' | 'offline' | string;
  last_seen_at: number | null;
  ephemeral_post_count: number;
}

export interface PeerWithStatus {
  peer: Peer;
  status: PeerConnectionStatus;
}

export interface LinkItem {
  url: string;
  title: string;
  description?: string | null;
}

export interface MediaAsset {
  media_id: string;
  post_id: string;
  media_type: 'image' | 'video' | string;
  mime_type: string;
  file_name: string;
  local_path: string;
  file_hash: string;
  size_bytes: number;
}

export type PostSource = 'local' | 'ephemeral' | 'cached';

export interface Post {
  post_id: string;
  author_pubkey: string;
  author_name: string;
  content_text: string;
  links: LinkItem[];
  media: MediaAsset[];
  created_at: number;
  updated_at?: number;
  signature: string;
  visibility?: 'friends' | 'public' | string;
  tags?: string[];
  source: PostSource;
}

export interface Comment {
  comment_id: string;
  post_id: string;
  author_pubkey: string;
  author_name: string;
  content_text: string;
  links?: LinkItem[];
  media?: MediaAsset[];
  created_at: number;
  updated_at?: number;
  signature: string;
}

export interface Reaction {
  reaction_id: string;
  post_id: string;
  author_pubkey: string;
  emoji: string;
  active: boolean;
  updated_at: number;
  signature: string;
}

export interface RecommendationReasonItem {
  code: string;
  param?: string | null;
}

export interface FeedItem {
  post: Post;
  comments: Comment[];
  reactions: Reaction[];
  verified: boolean;
  pinned_by_rule: string | null;
  author_online: boolean;
  author_circles: string[];
  display_author_name: string;
  recommendation_score?: number | null;
  recommendation_reasons?: string[];
  recommendation_reason_items?: RecommendationReasonItem[];
  is_public_discovery?: boolean;
  reach_count?: number | null;
  comment_reactions?: Record<string, Reaction[]>;
}

export interface UserInterest {
  keyword: string;
  weight: number;
  source: 'manual' | 'learned' | string;
  updated_at: number;
}

export interface InteractionSignal {
  post_id?: string;
  author_pubkey?: string;
  event_type:
    | 'view_expand'
    | 'media_open'
    | 'video_play'
    | 'like'
    | 'comment'
    | 'search'
    | 'not_interested';
  media_type?: 'text' | 'image' | 'video';
  dwell_ms?: number;
  keywords?: string[];
}

export interface RecommenderProfile {
  learning_enabled: boolean;
  preferred_media: string;
  freshness_weight: number;
  interest_weight: number;
  media_weight: number;
  affinity_weight: number;
  interests: UserInterest[];
  total_signals: number;
}

export interface FeedResult {
  items: FeedItem[];
  filtered_out_count: number;
  rules_active: boolean;
}

export interface FilterRule {
  rule_id: string;
  rule_type: 'mute_keyword' | 'pin_keyword' | 'media_only' | string;
  pattern: string;
  enabled: boolean;
  created_at: number;
}

export interface TicketPayload {
  ticket: string;
  pubkey: string;
  display_name: string;
  relay_url: string | null;
  direct_addrs: string[];
  qr_svg: string;
}

export interface LanQrPayload {
  lan_url: string | null;
  pair_token: string;
  qr_svg: string | null;
}
