import {
  formatRelativeTimeForLocale,
  formatText,
  getStoredLocale,
  translateBackendError,
} from './i18n';
import type {
  AiConfigResponse,
  AiToolDefinition,
  AppSettings,
  Circle,
  Comment,
  ConversationSummary,
  DirectMessage,
  DiscoveredPeer,
  FeedResult,
  FilterRule,
  FriendRequestResult,
  IdentityInfo,
  InteractionSignal,
  LanQrPayload,
  LinkItem,
  NodeStatus,
  PeerConnectionStatus,
  PeerWithStatus,
  Post,
  ProfileDetails,
  Reaction,
  RecommenderProfile,
  RecoveryStatus,
  SuggestedFriend,
  TicketPayload,
  UserInterest,
} from './types';

async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const headers = new Headers(init?.headers);
  if (!headers.has('X-HereOn-CSRF')) {
    headers.set('X-HereOn-CSRF', '1');
  }
  const res = await fetch(url, {
    credentials: 'include',
    cache: 'no-store',
    ...init,
    headers,
  });
  if (!res.ok) {
    const locale = getStoredLocale();
    let msg = formatText(locale, 'error.httpStatus', { status: res.status });
    try {
      const data = await res.json();
      if (data?.error) msg = translateBackendError(locale, String(data.error));
    } catch {
      // 忽略非 JSON 錯誤體
    }
    throw new Error(msg);
  }
  if (res.status === 204) {
    return undefined as T;
  }
  return (await res.json()) as T;
}

/** 透過 XHR 上傳帶有圖片／影片的表單，即時回報 0–100% 上傳進度。 */
function uploadFormWithProgress<T>(
  url: string,
  form: FormData,
  onProgress?: (pct: number) => void,
  method = 'POST',
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open(method, url, true);
    xhr.withCredentials = true;
    xhr.setRequestHeader('X-HereOn-CSRF', '1');

    xhr.upload.onprogress = (ev) => {
      if (onProgress && ev.lengthComputable && ev.total > 0) {
        onProgress(Math.min(99, Math.round((ev.loaded / ev.total) * 100)));
      }
    };

    xhr.onload = () => {
      let parsed: unknown = undefined;
      if (xhr.responseText) {
        try {
          parsed = JSON.parse(xhr.responseText);
        } catch {
          // ignore non-JSON
        }
      }
      if (xhr.status >= 200 && xhr.status < 300) {
        onProgress?.(100);
        resolve(parsed as T);
      } else {
        const locale = getStoredLocale();
        const rawErr =
          parsed && typeof parsed === 'object' && 'error' in parsed
            ? String((parsed as { error?: unknown }).error || '')
            : '';
        const errMsg = rawErr
          ? translateBackendError(locale, rawErr)
          : formatText(locale, 'error.httpStatus', { status: xhr.status });
        reject(new Error(errMsg));
      }
    };

    xhr.onerror = () => {
      reject(new Error(formatText(getStoredLocale(), 'common.unknownError')));
    };

    xhr.send(form);
  });
}

export const api = {
  getStatus: () => requestJson<NodeStatus>('/api/status'),

  initIdentity: (
    display_name: string,
    password: string,
    options?: {
      password_hint?: string;
      security_question?: string;
      security_answer?: string;
    },
  ) =>
    requestJson<NodeStatus>('/api/identity/init', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        display_name,
        password,
        password_hint: options?.password_hint || undefined,
        security_question: options?.security_question || undefined,
        security_answer: options?.security_answer || undefined,
      }),
    }),

  unlockIdentity: (password: string) =>
    requestJson<NodeStatus>('/api/identity/unlock', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ password }),
    }),

  lockIdentity: () =>
    requestJson<void>('/api/identity/lock', { method: 'POST' }),

  verifyPassword: (password: string) =>
    requestJson<{ valid: boolean }>('/api/identity/verify-password', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ password }),
    }),

  changePassword: (old_password: string, new_password: string) =>
    requestJson<{ ok: boolean; message: string }>('/api/identity/password', {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ old_password, new_password }),
    }),

  getRecoveryStatus: () =>
    requestJson<RecoveryStatus>('/api/identity/recovery/status'),

  regenerateRecoveryKey: (current_password: string) =>
    requestJson<{ recovery_key: string; recovery: RecoveryStatus }>(
      '/api/identity/recovery/key/regenerate',
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ current_password }),
      },
    ),

  updateRecoveryOptions: (payload: {
    current_password: string;
    password_hint?: string;
    security_question?: string;
    security_answer?: string;
    clear_security_question?: boolean;
  }) =>
    requestJson<RecoveryStatus>('/api/identity/recovery/options', {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    }),

  recoverPassword: (
    method: 'recovery_key' | 'security_answer',
    secret: string,
    new_password: string,
  ) =>
    requestJson<NodeStatus>('/api/identity/recover', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ method, secret, new_password }),
    }),

  resetLocalIdentity: (confirm: string) =>
    requestJson<NodeStatus>('/api/identity/reset', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ confirm }),
    }),

  updateProfile: (display_name: string, bio: string, profile?: ProfileDetails) =>
    requestJson<IdentityInfo>('/api/identity/profile', {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ display_name, bio, profile }),
    }),

  uploadAvatar: (file: File, onProgress?: (pct: number) => void) => {
    const form = new FormData();
    form.append('file', file);
    return uploadFormWithProgress<IdentityInfo>('/api/identity/avatar', form, onProgress);
  },

  deleteAvatar: () =>
    requestJson<IdentityInfo>('/api/identity/avatar', { method: 'DELETE' }),

  uploadCover: (file: File, onProgress?: (pct: number) => void) => {
    const form = new FormData();
    form.append('file', file);
    return uploadFormWithProgress<IdentityInfo>('/api/identity/cover', form, onProgress);
  },

  deleteCover: () =>
    requestJson<IdentityInfo>('/api/identity/cover', { method: 'DELETE' }),

  listConversations: () => requestJson<ConversationSummary[]>('/api/messages'),

  getDirectMessages: (peerPubkey: string) =>
    requestJson<DirectMessage[]>(`/api/messages/${encodeURIComponent(peerPubkey)}`),

  sendDirectMessage: (
    peerPubkey: string,
    content_text: string,
    files: File[] = [],
    onProgress?: (pct: number) => void,
  ) => {
    if (files.length > 0) {
      const form = new FormData();
      form.append('content_text', content_text);
      for (const file of files) {
        form.append('files', file);
      }
      return uploadFormWithProgress<DirectMessage>(
        `/api/messages/${encodeURIComponent(peerPubkey)}`,
        form,
        onProgress,
      );
    }
    return requestJson<DirectMessage>(`/api/messages/${encodeURIComponent(peerPubkey)}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ content_text }),
    });
  },

  markConversationRead: (peerPubkey: string) =>
    requestJson<void>(`/api/messages/${encodeURIComponent(peerPubkey)}/read`, {
      method: 'POST',
    }),

  deleteDirectMessage: (msgId: string) =>
    requestJson<void>(`/api/messages/item/${encodeURIComponent(msgId)}`, {
      method: 'DELETE',
    }),

  clearConversation: (peerPubkey: string) =>
    requestJson<{ deleted: number }>(`/api/messages/${encodeURIComponent(peerPubkey)}`, {
      method: 'DELETE',
    }),

  getFeed: (params: {
    mode?: 'chronological' | 'recommended';
    circle?: string;
    include_self?: boolean;
    bypass_rules?: boolean;
    limit?: number;
    author_pubkey?: string;
  }) => {
    const qs = new URLSearchParams();
    if (params.mode) qs.set('mode', params.mode);
    if (params.circle && params.circle !== '全部') qs.set('circle', params.circle);
    if (params.include_self !== undefined) qs.set('include_self', String(params.include_self));
    if (params.bypass_rules !== undefined) qs.set('bypass_rules', String(params.bypass_rules));
    if (params.limit) qs.set('limit', String(params.limit));
    if (params.author_pubkey) qs.set('author_pubkey', params.author_pubkey);
    return requestJson<FeedResult>(`/api/feed?${qs.toString()}`);
  },

  searchPosts: (
    params:
      | string
      | {
          q?: string;
          circle?: string;
          author_pubkey?: string;
          media_type?: string;
          days?: number;
          limit?: number;
        },
    circleLegacy?: string,
  ) => {
    const qs = new URLSearchParams();
    if (typeof params === 'string') {
      qs.set('q', params);
      if (circleLegacy && circleLegacy !== '全部') qs.set('circle', circleLegacy);
    } else {
      if (params.q) qs.set('q', params.q);
      if (params.circle && params.circle !== '全部') qs.set('circle', params.circle);
      if (params.author_pubkey) qs.set('author_pubkey', params.author_pubkey);
      if (params.media_type && params.media_type !== 'all') qs.set('media_type', params.media_type);
      if (params.days && params.days > 0) qs.set('days', String(params.days));
      if (params.limit) qs.set('limit', String(params.limit));
    }
    return requestJson<FeedResult>(`/api/search?${qs.toString()}`);
  },

  createPost: (
    content_text: string,
    links: LinkItem[],
    files: File[],
    visibility: 'friends' | 'public' = 'friends',
    onProgress?: (pct: number) => void,
  ) => {
    const form = new FormData();
    form.append('content_text', content_text);
    form.append('visibility', visibility);
    form.append('links_json', JSON.stringify(links));
    for (const file of files) {
      form.append('files', file);
    }
    if (files.length > 0 && onProgress) {
      return uploadFormWithProgress<Post>('/api/posts', form, onProgress);
    }
    return requestJson<Post>('/api/posts', {
      method: 'POST',
      body: form,
    });
  },

  editPost: (
    postId: string,
    content_text: string,
    visibility?: 'friends' | 'public' | string
  ) =>
    requestJson<Post>(`/api/posts/${encodeURIComponent(postId)}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ content_text, visibility }),
    }),

  deletePost: (postId: string) =>
    requestJson<void>(`/api/posts/${encodeURIComponent(postId)}`, {
      method: 'DELETE',
    }),

  recordPostView: (postId: string) =>
    requestJson<void>(`/api/posts/${encodeURIComponent(postId)}/view`, {
      method: 'POST',
    }),

  createComment: (
    postId: string,
    content_text: string,
    files: File[] = [],
    onProgress?: (pct: number) => void,
  ) => {
    if (files.length > 0) {
      const form = new FormData();
      form.append('content_text', content_text);
      for (const file of files) {
        form.append('files', file);
      }
      if (onProgress) {
        return uploadFormWithProgress<Comment>(
          `/api/posts/${encodeURIComponent(postId)}/comments`,
          form,
          onProgress,
        );
      }
      return requestJson<Comment>(`/api/posts/${encodeURIComponent(postId)}/comments`, {
        method: 'POST',
        body: form,
      });
    }
    return requestJson<Comment>(`/api/posts/${encodeURIComponent(postId)}/comments`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ content_text }),
    });
  },

  editComment: (commentId: string, content_text: string) =>
    requestJson<Comment>(`/api/comments/${encodeURIComponent(commentId)}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ content_text }),
    }),

  deleteComment: (commentId: string) =>
    requestJson<void>(`/api/comments/${encodeURIComponent(commentId)}`, {
      method: 'DELETE',
    }),

  toggleCommentReaction: (commentId: string, emoji: string) =>
    requestJson<Reaction>(`/api/comments/${encodeURIComponent(commentId)}/reactions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ emoji }),
    }),

  toggleReaction: (postId: string, emoji: string) =>
    requestJson<Reaction>(`/api/posts/${encodeURIComponent(postId)}/reactions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ emoji }),
    }),

  listPeers: () => requestJson<PeerWithStatus[]>('/api/peers'),

  discoverNearby: () => requestJson<DiscoveredPeer[]>('/api/discover'),

  getFriendSuggestions: () => requestJson<SuggestedFriend[]>('/api/friends/suggestions'),

  sendFriendRequest: (
    ticket: string,
    alias: string,
    circles: string[],
    message?: string
  ) =>
    requestJson<FriendRequestResult>('/api/friends/request', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ ticket, alias, circles, message }),
    }),

  acceptFriendRequest: (pubkey: string, alias?: string, circles?: string[]) =>
    requestJson<PeerWithStatus>(
      `/api/friends/requests/${encodeURIComponent(pubkey)}/accept`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ alias, circles }),
      }
    ),

  rejectFriendRequest: (pubkey: string) =>
    requestJson<void>(
      `/api/friends/requests/${encodeURIComponent(pubkey)}/reject`,
      {
        method: 'POST',
      }
    ),

  resendFriendRequest: (pubkey: string) =>
    requestJson<FriendRequestResult>(
      `/api/friends/requests/${encodeURIComponent(pubkey)}/resend`,
      {
        method: 'POST',
      }
    ),

  blockPeer: (pubkey: string) =>
    requestJson<PeerWithStatus>(`/api/peers/${encodeURIComponent(pubkey)}/block`, {
      method: 'POST',
    }),

  addPeer: (ticket: string, alias: string, circles: string[]) =>
    requestJson<PeerWithStatus>('/api/peers', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ ticket, alias, circles }),
    }),

  updatePeer: (
    pubkey: string,
    payload: { alias?: string; circles?: string[]; is_allowed?: boolean }
  ) =>
    requestJson<PeerWithStatus>(`/api/peers/${encodeURIComponent(pubkey)}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    }),

  deletePeer: (pubkey: string) =>
    requestJson<void>(`/api/peers/${encodeURIComponent(pubkey)}`, {
      method: 'DELETE',
    }),

  syncPeer: (pubkey: string) =>
    requestJson<PeerConnectionStatus>(`/api/peers/${encodeURIComponent(pubkey)}/sync`, {
      method: 'POST',
    }),

  reconnectPeers: () =>
    requestJson<{ synced_peers: number }>('/api/peers/reconnect', {
      method: 'POST',
    }),

  disconnectPeer: (pubkey: string) =>
    requestJson<void>(`/api/peers/${encodeURIComponent(pubkey)}/disconnect`, {
      method: 'POST',
    }),

  getMyTicket: () => requestJson<TicketPayload>('/api/my-ticket'),

  getLanQr: () => requestJson<LanQrPayload>('/api/lan-qr'),

  rotateLanQr: () => requestJson<LanQrPayload>('/api/lan-qr/rotate', { method: 'POST' }),

  listCircles: () => requestJson<Circle[]>('/api/circles'),

  createCircle: (name: string, color?: string) =>
    requestJson<Circle>('/api/circles', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name, color }),
    }),

  deleteCircle: (name: string) =>
    requestJson<void>(`/api/circles/${encodeURIComponent(name)}`, {
      method: 'DELETE',
    }),

  listFilters: () => requestJson<FilterRule[]>('/api/filters'),

  addFilter: (rule_type: string, pattern: string) =>
    requestJson<FilterRule>('/api/filters', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ rule_type, pattern }),
    }),

  toggleFilter: (ruleId: string) =>
    requestJson<FilterRule>(`/api/filters/${encodeURIComponent(ruleId)}`, {
      method: 'PATCH',
    }),

  deleteFilter: (ruleId: string) =>
    requestJson<void>(`/api/filters/${encodeURIComponent(ruleId)}`, {
      method: 'DELETE',
    }),

  getSettings: () => requestJson<AppSettings>('/api/settings'),

  updateSettings: (settings: AppSettings) =>
    requestJson<AppSettings>('/api/settings', {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(settings),
    }),

  getRecommendProfile: () => requestJson<RecommenderProfile>('/api/recommend/profile'),

  addRecommendInterest: (keyword: string, weight?: number) =>
    requestJson<UserInterest>('/api/recommend/interests', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ keyword, weight }),
    }),

  deleteRecommendInterest: (keyword: string) =>
    requestJson<void>(`/api/recommend/interests/${encodeURIComponent(keyword)}`, {
      method: 'DELETE',
    }),

  sendRecommendSignal: (signal: InteractionSignal) =>
    requestJson<void>('/api/recommend/signal', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(signal),
    }),

  clearRecommendHistory: () =>
    requestJson<void>('/api/recommend/history/clear', { method: 'POST' }),

  getAiConfig: () => requestJson<AiConfigResponse>('/api/ai/config'),

  rotateAiToken: () =>
    requestJson<{ token: string }>('/api/ai/token/rotate', { method: 'POST' }),

  listAiTools: () => requestJson<{ tools: AiToolDefinition[] }>('/api/ai/tools'),

  callAiTool: (tool: string, args: Record<string, unknown> = {}) =>
    requestJson<{ ok: boolean; result: Record<string, unknown> }>('/api/ai/call', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ tool, arguments: args }),
    }),

  clearPeerCache: () =>
    requestJson<{ removed_posts: number }>('/api/cache/clear', { method: 'POST' }),

  exportBackup: async (password: string) => {
    const res = await fetch('/api/backup/export', {
      method: 'POST',
      credentials: 'include',
      headers: {
        'Content-Type': 'application/json',
        'X-HereOn-CSRF': '1',
      },
      body: JSON.stringify({ password }),
    });
    if (!res.ok) {
      const locale = getStoredLocale();
      let msg = formatText(locale, 'error.exportBackupFailed');
      try {
        const d = await res.json();
        if (d?.error) msg = translateBackendError(locale, String(d.error));
      } catch {
        // ignore
      }
      throw new Error(msg);
    }
    return await res.blob();
  },

  restoreBackup: (file: File, password: string) => {
    const form = new FormData();
    form.append('password', password);
    form.append('file', file);
    return requestJson<{ message: string }>('/api/backup/restore', {
      method: 'POST',
      body: form,
    });
  },
};

export function formatRelativeTime(ts: number): string {
  return formatRelativeTimeForLocale(getStoredLocale(), ts);
}

export function shortPubkey(pk: string): string {
  if (pk.length <= 16) return pk;
  return `${pk.slice(0, 8)}…${pk.slice(-6)}`;
}
