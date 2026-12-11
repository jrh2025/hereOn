import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  ArrowLeft,
  Check,
  CheckCheck,
  ImagePlus,
  Maximize2,
  MessageSquare,
  Send,
  Trash2,
  Video,
  X,
} from 'lucide-react';
import { api } from '../api';
import { useI18n } from '../i18n';
import {
  isImageCompressionEnabled,
  prepareFilesForUpload,
} from '../mediaUtils';
import type { ConversationSummary, DirectMessage } from '../types';
import { Avatar } from './Avatar';
import { useConfirm } from './ConfirmDialog';
import { RichText } from './RichText';

interface Props {
  ownPubkey: string;
  initialPeerPubkey?: string | null;
  refreshNonce?: number;
  onUnreadChanged?: () => void;
  onOpenFriendProfile?: (pubkey: string) => void;
  onToast: (msg: string) => void;
}

const VIDEO_EXT_RE = /\.(mp4|mov|webm|m4v|3gp|mkv|avi)$/i;

function requestVideoFullscreen(videoEl: HTMLVideoElement | null) {
  if (!videoEl) return;
  const anyEl = videoEl as HTMLVideoElement & {
    webkitEnterFullscreen?: () => void;
    webkitRequestFullscreen?: () => Promise<void> | void;
  };
  if (anyEl.requestFullscreen) {
    anyEl.requestFullscreen().catch(() => {
      anyEl.webkitEnterFullscreen?.();
    });
  } else if (anyEl.webkitRequestFullscreen) {
    anyEl.webkitRequestFullscreen();
  } else if (anyEl.webkitEnterFullscreen) {
    anyEl.webkitEnterFullscreen();
  }
}

export const MessagesPanel: React.FC<Props> = ({
  ownPubkey,
  initialPeerPubkey,
  refreshNonce = 0,
  onUnreadChanged,
  onOpenFriendProfile,
  onToast,
}) => {
  const { t, formatRelativeTime } = useI18n();
  const confirmDialog = useConfirm();
  const [conversations, setConversations] = useState<ConversationSummary[]>([]);
  const [selectedPeer, setSelectedPeer] = useState<string | null>(initialPeerPubkey ?? null);
  const [messages, setMessages] = useState<DirectMessage[]>([]);
  const [loadingList, setLoadingList] = useState(true);
  const [loadingChat, setLoadingChat] = useState(false);

  const [text, setText] = useState('');
  const [files, setFiles] = useState<File[]>([]);
  const [previews, setPreviews] = useState<{ url: string; isVideo: boolean; name: string }[]>([]);
  const [sending, setSending] = useState(false);
  const [uploadProgress, setUploadProgress] = useState<number | null>(null);
  const [lightboxSrc, setLightboxSrc] = useState<string | null>(null);
  const [deletingMsgId, setDeletingMsgId] = useState<string | null>(null);
  const [clearingChat, setClearingChat] = useState(false);

  const messagesEndRef = useRef<HTMLDivElement | null>(null);
  const videoRefs = useRef<Record<string, HTMLVideoElement | null>>({});

  useEffect(() => {
    if (initialPeerPubkey) {
      setSelectedPeer(initialPeerPubkey);
    }
  }, [initialPeerPubkey]);

  const loadConversations = useCallback(async () => {
    try {
      const list = await api.listConversations();
      setConversations(list);
    } catch {
      // ignore
    } finally {
      setLoadingList(false);
    }
  }, []);

  const loadChat = useCallback(
    async (peerPk: string) => {
      setLoadingChat(true);
      try {
        const list = await api.getDirectMessages(peerPk);
        setMessages(list);
        await api.markConversationRead(peerPk).catch(() => {});
        onUnreadChanged?.();
        void loadConversations();
      } catch {
        setMessages([]);
      } finally {
        setLoadingChat(false);
      }
    },
    [loadConversations, onUnreadChanged],
  );

  useEffect(() => {
    loadConversations();
  }, [loadConversations, refreshNonce]);

  useEffect(() => {
    if (selectedPeer) {
      void loadChat(selectedPeer);
    }
  }, [selectedPeer, refreshNonce, loadChat]);

  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [messages.length]);

  const activeConversation = conversations.find((c) => c.peer_pubkey === selectedPeer) ?? null;

  const handleSelectFiles = (selected: FileList | null) => {
    if (!selected || selected.length === 0) return;
    const nextFiles = [...files];
    const nextPreviews = [...previews];
    Array.from(selected).forEach((file) => {
      nextFiles.push(file);
      const isVideo = file.type.startsWith('video/') || VIDEO_EXT_RE.test(file.name);
      nextPreviews.push({
        url: URL.createObjectURL(file),
        isVideo,
        name: file.name,
      });
    });
    setFiles(nextFiles);
    setPreviews(nextPreviews);
  };

  const removeFile = (idx: number) => {
    URL.revokeObjectURL(previews[idx].url);
    setFiles((prev) => prev.filter((_, i) => i !== idx));
    setPreviews((prev) => prev.filter((_, i) => i !== idx));
  };

  const handleSend = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedPeer || sending) return;
    if (!text.trim() && files.length === 0) return;

    setSending(true);
    setUploadProgress(files.length > 0 ? 5 : null);
    try {
      const preparedFiles = await prepareFilesForUpload(files, isImageCompressionEnabled());
      const sent = await api.sendDirectMessage(
        selectedPeer,
        text.trim(),
        preparedFiles,
        preparedFiles.length > 0 ? (pct) => setUploadProgress(pct) : undefined,
      );
      previews.forEach((p) => URL.revokeObjectURL(p.url));
      setText('');
      setFiles([]);
      setPreviews([]);
      setMessages((prev) => [...prev, sent]);
      void loadConversations();
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('messages.sendFailed'));
    } finally {
      setSending(false);
      setUploadProgress(null);
    }
  };

  const handleDeleteMessage = async (dm: DirectMessage) => {
    if (deletingMsgId || clearingChat) return;
    const mine = dm.sender_pubkey === ownPubkey;
    const confirmText = mine ? t('messages.confirmDeleteOwn') : t('messages.confirmDeleteLocal');
    const ok = await confirmDialog({
      title: t('messages.deleteModalTitle'),
      message: confirmText,
      confirmLabel: t('common.delete'),
      tone: 'danger',
    });
    if (!ok) return;
    setDeletingMsgId(dm.msg_id);
    try {
      await api.deleteDirectMessage(dm.msg_id);
      setMessages((prev) => prev.filter((item) => item.msg_id !== dm.msg_id));
      onUnreadChanged?.();
      void loadConversations();
      onToast(t('messages.deletedToast'));
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('messages.deleteFailed'));
    } finally {
      setDeletingMsgId(null);
    }
  };

  const handleClearConversation = async () => {
    if (!selectedPeer || clearingChat || deletingMsgId) return;
    const peerName = activeConversation?.peer_alias || t('common.friendFallback');
    const ok = await confirmDialog({
      title: t('messages.clearModalTitle'),
      message: t('messages.confirmClearChat', { name: peerName }),
      confirmLabel: t('messages.clearChatBtn'),
      tone: 'danger',
    });
    if (!ok) return;
    setClearingChat(true);
    try {
      await api.clearConversation(selectedPeer);
      setMessages([]);
      onUnreadChanged?.();
      void loadConversations();
      onToast(t('messages.clearedToast'));
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('messages.clearFailed'));
    } finally {
      setClearingChat(false);
    }
  };

  return (
    <div className="space-y-4">
      {!selectedPeer ? (
        <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-3">
          <div className="flex items-center justify-between">
            <h1 className="font-bold text-base flex items-center gap-2">
              <MessageSquare className="w-5 h-5 text-[var(--accent)]" />
              {t('messages.title')}
            </h1>
            <span className="text-[11px] text-[var(--text-muted)]">{t('messages.badge')}</span>
          </div>

          {loadingList ? (
            <p className="text-xs text-[var(--text-muted)] py-6 text-center">
              {t('messages.loadingList')}
            </p>
          ) : conversations.length === 0 ? (
            <div className="rounded-2xl bg-[var(--bg)] p-6 text-center text-xs text-[var(--text-muted)] leading-relaxed">
              {t('messages.emptyList')}
            </div>
          ) : (
            <div className="space-y-2">
              {conversations.map((conv) => {
                const lastText = conv.last_message
                  ? conv.last_message.content_text.trim() || t('messages.mediaPreview')
                  : t('messages.tapToStart');
                return (
                  <button
                    key={conv.peer_pubkey}
                    type="button"
                    onClick={() => setSelectedPeer(conv.peer_pubkey)}
                    className="w-full flex items-center justify-between gap-3 rounded-2xl border border-[var(--border)] bg-[var(--bg)] hover:border-[var(--accent)]/60 p-3.5 text-left cursor-pointer transition"
                  >
                    <div className="flex items-center gap-3 min-w-0">
                      <div className="relative shrink-0">
                        <Avatar
                          name={conv.peer_alias}
                          avatarMediaId={conv.avatar_media_id}
                          sizeClass="w-11 h-11"
                        />
                        <span
                          className={`absolute -bottom-0.5 -right-0.5 w-3 h-3 rounded-full border-2 border-[var(--bg)] ${
                            conv.online ? 'bg-emerald-500' : 'bg-stone-400'
                          }`}
                        />
                      </div>
                      <div className="min-w-0">
                        <div className="flex items-center gap-2">
                          <span className="font-bold text-sm truncate">{conv.peer_alias}</span>
                          {conv.last_message && (
                            <span className="text-[11px] text-[var(--text-muted)] shrink-0">
                              {formatRelativeTime(conv.last_message.created_at)}
                            </span>
                          )}
                        </div>
                        <p className="text-xs text-[var(--text-muted)] truncate mt-0.5">{lastText}</p>
                      </div>
                    </div>
                    {conv.unread_count > 0 && (
                      <span className="min-w-5 h-5 px-1.5 rounded-full bg-red-500 text-white text-[11px] font-bold flex items-center justify-center shrink-0">
                        {conv.unread_count}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          )}
        </section>
      ) : (
        <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] overflow-hidden flex flex-col min-h-[68vh] max-h-[78vh]">
          {/* 聊天室頂部列 */}
          <div className="px-4 py-3 border-b border-[var(--border)] flex items-center justify-between gap-2 bg-[var(--surface)]">
            <div className="flex items-center gap-2.5 min-w-0">
              <button
                type="button"
                onClick={() => setSelectedPeer(null)}
                className="p-2 rounded-xl border border-[var(--border)] hover:bg-[var(--surface-muted)] cursor-pointer shrink-0"
                title={t('messages.backToList')}
              >
                <ArrowLeft className="w-4 h-4" />
              </button>
              <Avatar
                name={activeConversation?.peer_alias || t('common.friendFallback')}
                avatarMediaId={activeConversation?.avatar_media_id}
                sizeClass="w-9 h-9"
              />
              <button
                type="button"
                onClick={() => onOpenFriendProfile?.(selectedPeer)}
                className="min-w-0 text-left cursor-pointer hover:opacity-80"
              >
                <p className="font-bold text-sm truncate">
                  {activeConversation?.peer_alias || t('messages.chatFallbackTitle')}
                </p>
                <p className="text-[11px] text-[var(--text-muted)]">
                  {activeConversation?.online ? t('messages.onlineHint') : t('messages.offlineHint')}
                </p>
              </button>
            </div>
            {messages.length > 0 && (
              <button
                type="button"
                onClick={() => void handleClearConversation()}
                disabled={clearingChat}
                className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] px-2.5 py-1.5 text-xs text-[var(--text-muted)] hover:text-[var(--danger)] hover:border-[var(--danger)]/40 cursor-pointer disabled:opacity-50 shrink-0"
                title={t('messages.clearChatBtn')}
              >
                <Trash2 className="w-3.5 h-3.5" />
                <span>{t('messages.clearChatBtn')}</span>
              </button>
            )}
          </div>

          {/* 訊息氣泡區 */}
          <div className="flex-1 overflow-y-auto p-4 space-y-3 bg-[var(--bg)]">
            {loadingChat && messages.length === 0 ? (
              <p className="text-xs text-[var(--text-muted)] text-center py-8">
                {t('messages.loadingChat')}
              </p>
            ) : messages.length === 0 ? (
              <p className="text-xs text-[var(--text-muted)] text-center py-8">
                {t('messages.emptyChat', {
                  name: activeConversation?.peer_alias || t('common.friendFallback'),
                })}
              </p>
            ) : (
              messages.map((dm) => {
                const mine = dm.sender_pubkey === ownPubkey;
                return (
                  <div
                    key={dm.msg_id}
                    className={`flex flex-col ${mine ? 'items-end' : 'items-start'}`}
                  >
                    <div
                      className={`max-w-[85%] rounded-2xl px-3.5 py-2.5 text-sm space-y-2 ${
                        mine
                          ? 'bg-[var(--accent)] text-white rounded-br-sm'
                          : 'bg-[var(--surface)] border border-[var(--border)] rounded-bl-sm'
                      }`}
                    >
                      {dm.content_text && (
                        <div className={mine ? '[&_a]:text-white [&_a]:underline' : ''}>
                          <RichText text={dm.content_text} />
                        </div>
                      )}

                      {dm.media && dm.media.length > 0 && (
                        <div className="space-y-1.5">
                          {dm.media.map((m) => {
                            const src = `/api/media/${encodeURIComponent(m.media_id)}`;
                            if (m.media_type === 'video') {
                              return (
                                <div
                                  key={m.media_id}
                                  className="relative rounded-xl overflow-hidden bg-black"
                                >
                                  <video
                                    ref={(el) => {
                                      videoRefs.current[m.media_id] = el;
                                    }}
                                    src={src}
                                    controls
                                    playsInline
                                    preload="metadata"
                                    className="max-w-full max-h-60"
                                  />
                                  <button
                                    type="button"
                                    onClick={() => requestVideoFullscreen(videoRefs.current[m.media_id])}
                                    className="inline-flex items-center gap-1 rounded-full bg-black/65 text-white px-2 py-0.5 text-[10px] absolute top-1.5 right-1.5 cursor-pointer"
                                  >
                                    <Maximize2 className="w-3 h-3" />
                                    {t('post.fullscreen')}
                                  </button>
                                </div>
                              );
                            }
                            return (
                              <button
                                key={m.media_id}
                                type="button"
                                onClick={() => setLightboxSrc(src)}
                                className="block rounded-xl overflow-hidden cursor-zoom-in"
                              >
                                <img
                                  src={src}
                                  alt={m.file_name}
                                  className="max-w-full max-h-64 object-cover"
                                />
                              </button>
                            );
                          })}
                        </div>
                      )}
                    </div>

                    <div className="mt-1 flex items-center gap-1.5 text-[10px] text-[var(--text-muted)] px-1">
                      <span>{formatRelativeTime(dm.created_at)}</span>
                      {mine && (
                        dm.read_at ? (
                          <span className="inline-flex items-center gap-0.5 text-[var(--verified)]">
                            <CheckCheck className="w-3 h-3" />
                            {t('messages.read')}
                          </span>
                        ) : (
                          <span className="inline-flex items-center gap-0.5">
                            <Check className="w-3 h-3" />
                            {t('messages.sent')}
                          </span>
                        )
                      )}
                      <button
                        type="button"
                        onClick={() => void handleDeleteMessage(dm)}
                        disabled={deletingMsgId === dm.msg_id || clearingChat}
                        className="p-0.5 rounded text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer disabled:opacity-40"
                        title={t('messages.deleteBtnTitle')}
                        aria-label={t('messages.deleteBtnTitle')}
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
                  </div>
                );
              })
            )}
            <div ref={messagesEndRef} />
          </div>

          {/* 底部輸入列 */}
          <form
            onSubmit={handleSend}
            className="p-3 border-t border-[var(--border)] bg-[var(--surface)] space-y-2"
          >
            {previews.length > 0 && (
              <div className="flex gap-2 overflow-x-auto pb-1">
                {previews.map((p, idx) => (
                  <div
                    key={`${p.name}-${idx}`}
                    className="relative w-20 h-16 rounded-xl overflow-hidden border border-[var(--border)] shrink-0 bg-black/5"
                  >
                    {p.isVideo ? (
                      <video src={p.url} className="w-full h-full object-cover" muted />
                    ) : (
                      <img src={p.url} alt={p.name} className="w-full h-full object-cover" />
                    )}
                    <button
                      type="button"
                      onClick={() => removeFile(idx)}
                      className="absolute top-0.5 right-0.5 w-5 h-5 rounded-full bg-black/70 text-white flex items-center justify-center cursor-pointer"
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </div>
                ))}
              </div>
            )}

            {uploadProgress !== null && (
              <div className="space-y-1">
                <div className="flex justify-between text-[11px] text-[var(--text-muted)]">
                  <span>{t('messages.sendingMedia')}</span>
                  <span>{uploadProgress}%</span>
                </div>
                <div className="h-1.5 rounded-full bg-[var(--surface-muted)] overflow-hidden">
                  <div
                    className="h-full bg-[var(--accent)] transition-all"
                    style={{ width: `${uploadProgress}%` }}
                  />
                </div>
              </div>
            )}

            <div className="flex items-center gap-1.5">
              <label
                title={t('messages.attachPhotoTitle')}
                className="p-2.5 rounded-xl border border-[var(--border)] bg-[var(--bg)] text-[var(--text-muted)] hover:text-[var(--accent)] cursor-pointer shrink-0"
              >
                <ImagePlus className="w-4 h-4" />
                <input
                  type="file"
                  accept="image/*"
                  multiple
                  onChange={(e) => {
                    handleSelectFiles(e.target.files);
                    e.target.value = '';
                  }}
                  className="hidden"
                />
              </label>
              <label
                title={t('messages.attachVideoTitle')}
                className="p-2.5 rounded-xl border border-[var(--border)] bg-[var(--bg)] text-[var(--text-muted)] hover:text-[var(--accent)] cursor-pointer shrink-0"
              >
                <Video className="w-4 h-4" />
                <input
                  type="file"
                  accept="video/*"
                  multiple
                  onChange={(e) => {
                    handleSelectFiles(e.target.files);
                    e.target.value = '';
                  }}
                  className="hidden"
                />
              </label>
              <input
                type="text"
                value={text}
                onChange={(e) => setText(e.target.value)}
                placeholder={t('messages.inputPlaceholder')}
                className="flex-1 min-w-0 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-sm outline-none focus:border-[var(--accent)]"
              />
              <button
                type="submit"
                disabled={sending || (!text.trim() && files.length === 0)}
                className="inline-flex items-center gap-1 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-4 py-2 text-sm font-semibold disabled:opacity-50 cursor-pointer shrink-0"
              >
                <Send className="w-4 h-4" />
              </button>
            </div>
          </form>
        </section>
      )}

      {lightboxSrc && (
        <div
          onClick={() => setLightboxSrc(null)}
          className="fixed inset-0 z-50 bg-black/85 flex items-center justify-center p-4 cursor-zoom-out"
        >
          <button
            type="button"
            onClick={() => setLightboxSrc(null)}
            className="absolute top-4 right-4 p-2 rounded-full bg-white/15 text-white cursor-pointer"
          >
            <X className="w-5 h-5" />
          </button>
          <img
            src={lightboxSrc}
            alt={t('messages.lightboxAlt')}
            className="max-w-full max-h-[90vh] rounded-2xl object-contain"
          />
        </div>
      )}
    </div>
  );
};
