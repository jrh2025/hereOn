import React, { useEffect, useRef, useState } from 'react';
import {
  Check,
  ExternalLink,
  Eye,
  EyeOff,
  Globe,
  HardDrive,
  ImagePlus,
  Lock,
  Maximize2,
  MessageCircle,
  Pencil,
  Pin,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Trash2,
  Video,
  Wifi,
  X,
} from 'lucide-react';
import { api, shortPubkey } from '../api';
import { useI18n } from '../i18n';
import { isImageCompressionEnabled, prepareFilesForUpload } from '../mediaUtils';
import type { FeedItem, InteractionSignal } from '../types';
import { Avatar } from './Avatar';
import { useConfirm } from './ConfirmDialog';
import { RichText } from './RichText';

interface Props {
  item: FeedItem;
  ownPubkey: string;
  authorAvatarId?: string | null;
  onRefresh: () => void;
  showRecommendReasons?: boolean;
  onOpenAuthor?: (pubkey: string) => void;
}

const REACTION_EMOJIS = ['👍', '❤️', '😂', '🔥', '🎉'];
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

export const PostCard: React.FC<Props> = ({
  item,
  ownPubkey,
  authorAvatarId,
  onRefresh,
  showRecommendReasons = false,
  onOpenAuthor,
}) => {
  const { t, formatRelativeTime, translateCircle, translateReason } = useI18n();
  const confirmDialog = useConfirm();
  const {
    post,
    comments,
    reactions,
    verified,
    pinned_by_rule,
    author_online,
    author_circles,
    display_author_name,
    recommendation_reasons = [],
    recommendation_reason_items = [],
    is_public_discovery = false,
    reach_count,
    comment_reactions = {},
  } = item;
  const isSelf = post.author_pubkey === ownPubkey;

  const cardRef = useRef<HTMLElement | null>(null);
  const viewReportedRef = useRef(false);
  const videoRefs = useRef<Record<string, HTMLVideoElement | null>>({});

  const [showProof, setShowProof] = useState(false);
  const [showComments, setShowComments] = useState(comments.length > 0);
  const [commentText, setCommentText] = useState('');
  const [commentFiles, setCommentFiles] = useState<File[]>([]);
  const [commentPreviews, setCommentPreviews] = useState<
    { url: string; isVideo: boolean; name: string }[]
  >([]);
  const [commentError, setCommentError] = useState<string | null>(null);
  const [commentProgress, setCommentProgress] = useState<number | null>(null);
  const [submittingComment, setSubmittingComment] = useState(false);

  const [deleting, setDeleting] = useState(false);
  const [isEditingPost, setIsEditingPost] = useState(false);
  const [editPostText, setEditPostText] = useState(post.content_text);
  const [editPostVisibility, setEditPostVisibility] = useState<'friends' | 'public'>(
    post.visibility === 'public' ? 'public' : 'friends',
  );
  const [savingPostEdit, setSavingPostEdit] = useState(false);
  const [editPostError, setEditPostError] = useState<string | null>(null);

  const [editingCommentId, setEditingCommentId] = useState<string | null>(null);
  const [editCommentText, setEditCommentText] = useState('');
  const [savingCommentEdit, setSavingCommentEdit] = useState(false);
  const [deletingCommentId, setDeletingCommentId] = useState<string | null>(null);

  const [lightboxSrc, setLightboxSrc] = useState<string | null>(null);

  useEffect(() => {
    setEditPostText(post.content_text);
    setEditPostVisibility(post.visibility === 'public' ? 'public' : 'friends');
  }, [post.post_id, post.content_text, post.visibility]);

  // 瀏覽他人貼文曝光時主動回報瀏覽回執，供發文本人統計觸及人數（每則貼文僅回報一次）
  useEffect(() => {
    viewReportedRef.current = false;
  }, [post.post_id]);

  useEffect(() => {
    if (isSelf || viewReportedRef.current) return;
    const el = cardRef.current;
    if (!el || typeof IntersectionObserver === 'undefined') {
      viewReportedRef.current = true;
      api.recordPostView(post.post_id).catch(() => {});
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting) && !viewReportedRef.current) {
          viewReportedRef.current = true;
          api.recordPostView(post.post_id).catch(() => {});
          observer.disconnect();
        }
      },
      { threshold: 0.35 },
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [isSelf, post.post_id]);

  const reactionCounts = REACTION_EMOJIS.map((emoji) => {
    const matched = reactions.filter((r) => r.emoji === emoji && r.active);
    const iReacted = matched.some((r) => r.author_pubkey === ownPubkey);
    return { emoji, count: matched.length, iReacted };
  });

  const primaryMediaType: InteractionSignal['media_type'] =
    post.media[0]?.media_type === 'video'
      ? 'video'
      : post.media[0]?.media_type === 'image'
        ? 'image'
        : 'text';

  const fireSignal = (
    event_type: InteractionSignal['event_type'],
    media_type: InteractionSignal['media_type'] = primaryMediaType,
  ) => {
    api
      .sendRecommendSignal({
        post_id: post.post_id,
        author_pubkey: post.author_pubkey,
        event_type,
        media_type,
      })
      .catch(() => {});
  };

  const handleToggleReaction = async (emoji: string) => {
    const alreadyReacted = reactions.some(
      (r) => r.emoji === emoji && r.active && r.author_pubkey === ownPubkey,
    );
    try {
      await api.toggleReaction(post.post_id, emoji);
      if (!alreadyReacted) {
        fireSignal('like', primaryMediaType);
      }
      onRefresh();
    } catch {
      // ignore
    }
  };

  const handleToggleCommentReaction = async (commentId: string, emoji: string) => {
    try {
      await api.toggleCommentReaction(commentId, emoji);
      onRefresh();
    } catch {
      // ignore
    }
  };

  const handleSelectCommentFiles = (selected: FileList | null) => {
    if (!selected || selected.length === 0) return;
    const nextFiles = [...commentFiles];
    const nextPreviews = [...commentPreviews];
    Array.from(selected).forEach((file) => {
      nextFiles.push(file);
      const isVideo = file.type.startsWith('video/') || VIDEO_EXT_RE.test(file.name);
      nextPreviews.push({
        url: URL.createObjectURL(file),
        isVideo,
        name: file.name,
      });
    });
    setCommentFiles(nextFiles);
    setCommentPreviews(nextPreviews);
  };

  const removeCommentFile = (idx: number) => {
    URL.revokeObjectURL(commentPreviews[idx].url);
    setCommentFiles((prev) => prev.filter((_, i) => i !== idx));
    setCommentPreviews((prev) => prev.filter((_, i) => i !== idx));
  };

  const handleSubmitComment = async (e: React.FormEvent) => {
    e.preventDefault();
    setCommentError(null);
    if (!commentText.trim() && commentFiles.length === 0) return;
    setSubmittingComment(true);
    setCommentProgress(commentFiles.length > 0 ? 5 : null);
    try {
      const preparedFiles = await prepareFilesForUpload(commentFiles, isImageCompressionEnabled());
      await api.createComment(
        post.post_id,
        commentText.trim(),
        preparedFiles,
        preparedFiles.length > 0 ? (pct) => setCommentProgress(pct) : undefined,
      );
      fireSignal('comment', primaryMediaType);
      commentPreviews.forEach((p) => URL.revokeObjectURL(p.url));
      setCommentText('');
      setCommentFiles([]);
      setCommentPreviews([]);
      setShowComments(true);
      onRefresh();
    } catch (err) {
      setCommentError(err instanceof Error ? err.message : t('post.commentFailed'));
    } finally {
      setSubmittingComment(false);
      setCommentProgress(null);
    }
  };

  const handleSavePostEdit = async (e: React.FormEvent) => {
    e.preventDefault();
    setEditPostError(null);
    if (!editPostText.trim() && post.media.length === 0) {
      setEditPostError(t('post.editEmptyError'));
      return;
    }
    setSavingPostEdit(true);
    try {
      await api.editPost(post.post_id, editPostText.trim(), editPostVisibility);
      setIsEditingPost(false);
      onRefresh();
    } catch (err) {
      setEditPostError(err instanceof Error ? err.message : t('post.editSaveError'));
    } finally {
      setSavingPostEdit(false);
    }
  };

  const handleSaveCommentEdit = async (commentId: string) => {
    if (!editCommentText.trim()) return;
    setSavingCommentEdit(true);
    try {
      await api.editComment(commentId, editCommentText.trim());
      setEditingCommentId(null);
      setEditCommentText('');
      onRefresh();
    } finally {
      setSavingCommentEdit(false);
    }
  };

  const handleDeleteComment = async (commentId: string) => {
    const ok = await confirmDialog({
      title: t('post.deleteCommentModalTitle'),
      message: t('post.deleteCommentConfirm'),
      confirmLabel: t('common.delete'),
      tone: 'danger',
    });
    if (!ok) {
      return;
    }
    setDeletingCommentId(commentId);
    try {
      await api.deleteComment(commentId);
      onRefresh();
    } finally {
      setDeletingCommentId(null);
    }
  };

  const handleNotInterested = async () => {
    try {
      await api.sendRecommendSignal({
        post_id: post.post_id,
        author_pubkey: post.author_pubkey,
        event_type: 'not_interested',
        media_type: primaryMediaType,
      });
      onRefresh();
    } catch {
      // ignore
    }
  };

  const handleDelete = async () => {
    const ok = await confirmDialog({
      title: t('post.deletePostModalTitle'),
      message: t('post.deletePostConfirm'),
      confirmLabel: t('common.delete'),
      tone: 'danger',
    });
    if (!ok) {
      return;
    }
    setDeleting(true);
    try {
      await api.deletePost(post.post_id);
      onRefresh();
    } finally {
      setDeleting(false);
    }
  };

  const sourceBadge = () => {
    if (post.source === 'local') {
      return (
        <span className="inline-flex items-center gap-1 rounded-full bg-[var(--surface-muted)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-muted)]">
          <HardDrive className="w-3 h-3" />
          {t('post.sourceLocal')}
        </span>
      );
    }
    if (post.source === 'ephemeral') {
      return (
        <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/12 px-2 py-0.5 text-[11px] font-medium text-emerald-700 dark:text-emerald-300">
          <Wifi className="w-3 h-3" />
          {author_online ? t('post.sourceOnline') : t('post.sourceEphemeral')}
        </span>
      );
    }
    return (
      <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/12 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:text-amber-300">
        <Sparkles className="w-3 h-3" />
        {t('post.sourceCached')}
      </span>
    );
  };

  const extraLinks = post.links.filter((l) => l.title && l.title !== l.url);

  return (
    <>
      <article
        ref={cardRef}
        className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4 sm:p-5 shadow-2xs transition"
      >
        {pinned_by_rule && (
          <div className="mb-2.5 inline-flex items-center gap-1.5 rounded-full bg-amber-500/12 px-2.5 py-0.5 text-xs font-medium text-amber-700 dark:text-amber-300">
            <Pin className="w-3 h-3" />
            {t('post.pinnedByRule', { rule: pinned_by_rule })}
          </div>
        )}

        {(is_public_discovery ||
          post.visibility === 'public' ||
          (showRecommendReasons &&
            (recommendation_reason_items.length > 0 || recommendation_reasons.length > 0))) && (
          <div className="mb-2.5 flex flex-wrap items-center gap-1.5">
            {(is_public_discovery || post.visibility === 'public') && (
              <span className="inline-flex items-center gap-1 rounded-full bg-sky-500/12 px-2.5 py-0.5 text-[11px] font-medium text-sky-700 dark:text-sky-300">
                <Globe className="w-3 h-3" />
                {is_public_discovery ? t('post.publicDiscoveryBadge') : t('post.publicBadge')}
              </span>
            )}
            {showRecommendReasons &&
              (recommendation_reason_items.length > 0
                ? recommendation_reason_items.map((r, idx) => (
                    <span
                      key={`${r.code}-${idx}`}
                      className="inline-flex items-center gap-1 rounded-full bg-[var(--accent)]/12 px-2.5 py-0.5 text-[11px] font-medium text-[var(--accent)]"
                    >
                      <Sparkles className="w-3 h-3" />
                      {translateReason(r.param ?? '', r)}
                    </span>
                  ))
                : recommendation_reasons.map((reason, idx) => (
                    <span
                      key={`${reason}-${idx}`}
                      className="inline-flex items-center gap-1 rounded-full bg-[var(--accent)]/12 px-2.5 py-0.5 text-[11px] font-medium text-[var(--accent)]"
                    >
                      <Sparkles className="w-3 h-3" />
                      {translateReason(reason)}
                    </span>
                  )))}
          </div>
        )}

        <header className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-3 min-w-0">
            <button
              type="button"
              onClick={() => onOpenAuthor?.(post.author_pubkey)}
              className="shrink-0 cursor-pointer hover:opacity-85 transition"
              title={
                isSelf
                  ? t('post.viewAboutMe')
                  : t('post.viewAuthorPosts', { name: display_author_name })
              }
            >
              <Avatar name={display_author_name} avatarMediaId={authorAvatarId} />
            </button>
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => onOpenAuthor?.(post.author_pubkey)}
                  className="font-bold text-sm sm:text-base truncate hover:text-[var(--accent)] cursor-pointer transition text-left"
                  title={
                    isSelf
                      ? t('post.viewAboutMe')
                      : t('post.viewAuthorPosts', { name: display_author_name })
                  }
                >
                  {display_author_name}
                </button>
                {sourceBadge()}
                {isSelf && (
                  <span
                    className="inline-flex items-center gap-1 rounded-full bg-[var(--surface-muted)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-muted)]"
                    title={t('post.reachTitle')}
                  >
                    <Eye className="w-3 h-3 text-[var(--accent)]" />
                    {t('post.reachCount', { count: reach_count ?? 0 })}
                  </span>
                )}
                {author_circles.map((c) => (
                  <span
                    key={c}
                    className="rounded-full border border-[var(--border)] px-2 py-0.5 text-[11px] text-[var(--text-muted)]"
                  >
                    {translateCircle(c)}
                  </span>
                ))}
              </div>
              <div className="flex flex-wrap items-center gap-2 text-xs text-[var(--text-muted)] mt-0.5">
                <time dateTime={new Date(post.created_at * 1000).toISOString()}>
                  {formatRelativeTime(post.created_at)}
                </time>
                {post.updated_at && post.updated_at > post.created_at && (
                  <span>{t('post.edited')}</span>
                )}
                <span>·</span>
                <button
                  type="button"
                  onClick={() => setShowProof((v) => !v)}
                  className={`inline-flex items-center gap-1 font-medium cursor-pointer ${
                    verified
                      ? 'text-[var(--verified)] hover:underline'
                      : 'text-red-600 dark:text-red-400'
                  }`}
                >
                  {verified ? (
                    <>
                      <ShieldCheck className="w-3.5 h-3.5" />
                      {t('post.verified')}
                    </>
                  ) : (
                    <>
                      <ShieldAlert className="w-3.5 h-3.5" />
                      {t('post.unverified')}
                    </>
                  )}
                </button>
              </div>
            </div>
          </div>

          {isSelf && (
            <div className="flex items-center gap-1 shrink-0">
              <button
                type="button"
                onClick={() => {
                  setEditPostText(post.content_text);
                  setEditPostVisibility(post.visibility === 'public' ? 'public' : 'friends');
                  setEditPostError(null);
                  setIsEditingPost((v) => !v);
                }}
                title={t('post.editPost')}
                className="p-2 rounded-xl text-[var(--text-muted)] hover:text-[var(--accent)] hover:bg-[var(--surface-muted)] transition cursor-pointer"
              >
                <Pencil className="w-4 h-4" />
              </button>
              <button
                type="button"
                disabled={deleting}
                onClick={handleDelete}
                title={t('post.deletePost')}
                className="p-2 rounded-xl text-[var(--text-muted)] hover:text-red-600 hover:bg-red-500/10 transition cursor-pointer"
              >
                <Trash2 className="w-4 h-4" />
              </button>
            </div>
          )}
        </header>

        {showProof && (
          <div className="mt-3 rounded-2xl bg-[var(--surface-muted)] p-3 text-[11px] font-mono text-[var(--text-muted)] space-y-1 break-all">
            <div>{t('post.proofAuthor', { pubkey: post.author_pubkey })}</div>
            <div>{t('post.proofId', { id: post.post_id })}</div>
            <div>{t('post.proofSig', { sig: post.signature.slice(0, 48) })}</div>
          </div>
        )}

        {isEditingPost ? (
          <form onSubmit={handleSavePostEdit} className="mt-3 space-y-2.5">
            <textarea
              value={editPostText}
              onChange={(e) => setEditPostText(e.target.value)}
              rows={3}
              className="w-full rounded-2xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-sm sm:text-base outline-none focus:border-[var(--accent)] leading-relaxed"
              placeholder={t('post.editPlaceholder')}
            />
            {editPostError && (
              <p className="text-xs text-red-600 dark:text-red-400">{editPostError}</p>
            )}
            <div className="flex flex-wrap items-center justify-between gap-2">
              <button
                type="button"
                onClick={() =>
                  setEditPostVisibility((v) => (v === 'friends' ? 'public' : 'friends'))
                }
                className={`inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium border cursor-pointer ${
                  editPostVisibility === 'public'
                    ? 'border-sky-500/50 bg-sky-500/12 text-sky-700 dark:text-sky-300'
                    : 'border-[var(--border)] bg-[var(--surface-muted)] text-[var(--text-muted)]'
                }`}
              >
                {editPostVisibility === 'public' ? (
                  <>
                    <Globe className="w-3.5 h-3.5" />
                    <span>{t('composer.visibilityPublic')}</span>
                  </>
                ) : (
                  <>
                    <Lock className="w-3.5 h-3.5" />
                    <span>{t('composer.visibilityFriends')}</span>
                  </>
                )}
              </button>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => setIsEditingPost(false)}
                  className="rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs font-medium text-[var(--text-muted)] cursor-pointer"
                >
                  {t('common.cancel')}
                </button>
                <button
                  type="submit"
                  disabled={savingPostEdit}
                  className="inline-flex items-center gap-1 rounded-xl bg-[var(--accent)] text-white px-3.5 py-1.5 text-xs font-semibold cursor-pointer disabled:opacity-60"
                >
                  <Check className="w-3.5 h-3.5" />
                  {savingPostEdit ? t('common.saving') : t('common.save')}
                </button>
              </div>
            </div>
          </form>
        ) : (
          post.content_text && (
            <RichText
              text={post.content_text}
              className="block mt-3 text-sm sm:text-base leading-relaxed"
            />
          )
        )}

        {extraLinks.length > 0 && (
          <div className="mt-3 space-y-2">
            {extraLinks.map((link, idx) => (
              <a
                key={`${link.url}-${idx}`}
                href={link.url}
                target="_blank"
                rel="noopener noreferrer"
                className="flex items-center justify-between gap-3 rounded-2xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 hover:border-[var(--accent)] transition"
              >
                <div className="min-w-0">
                  <p className="text-sm font-semibold truncate">{link.title}</p>
                  <p className="text-xs text-[var(--text-muted)] truncate">{link.url}</p>
                </div>
                <ExternalLink className="w-4 h-4 text-[var(--accent)] shrink-0" />
              </a>
            ))}
          </div>
        )}

        {post.media.length > 0 && (
          <div
            className={`mt-3 grid gap-2 ${
              post.media.length === 1 ? 'grid-cols-1' : 'grid-cols-1 sm:grid-cols-2'
            }`}
          >
            {post.media.map((m) => {
              const src = `/api/media/${encodeURIComponent(m.media_id)}`;
              if (m.media_type === 'video') {
                return (
                  <div
                    key={m.media_id}
                    className="relative rounded-2xl overflow-hidden border border-[var(--border)] bg-black"
                  >
                    <video
                      ref={(el) => {
                        videoRefs.current[m.media_id] = el;
                      }}
                      src={src}
                      controls
                      playsInline
                      preload="metadata"
                      onPlay={() => fireSignal('video_play', 'video')}
                      className="w-full max-h-[420px]"
                    />
                    <button
                      type="button"
                      onClick={() => requestVideoFullscreen(videoRefs.current[m.media_id])}
                      title={t('post.fullscreenTitle')}
                      className="inline-flex items-center gap-1 rounded-full bg-black/65 hover:bg-black/85 text-white px-2.5 py-1 text-[11px] font-medium absolute top-2 right-2 cursor-pointer transition"
                    >
                      <Maximize2 className="w-3 h-3" />
                      <span>{t('post.fullscreen')}</span>
                    </button>
                  </div>
                );
              }
              return (
                <button
                  key={m.media_id}
                  type="button"
                  onClick={() => {
                    setLightboxSrc(src);
                    fireSignal('media_open', 'image');
                  }}
                  className="rounded-2xl overflow-hidden border border-[var(--border)] bg-[var(--surface-muted)] cursor-zoom-in block w-full"
                >
                  <img
                    src={src}
                    alt={m.file_name}
                    loading="lazy"
                    className="w-full max-h-[440px] object-cover"
                  />
                </button>
              );
            })}
          </div>
        )}

        <footer className="mt-4 pt-3 border-t border-[var(--border)] flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-1.5" title={t('post.reactionTitle')}>
            {reactionCounts.map(({ emoji, count, iReacted }) => (
              <button
                key={emoji}
                type="button"
                onClick={() => handleToggleReaction(emoji)}
                className={`inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium border transition cursor-pointer ${
                  iReacted
                    ? 'border-[var(--accent)] bg-[var(--accent)]/12 text-[var(--accent)]'
                    : 'border-[var(--border)] bg-[var(--bg)] text-[var(--text-muted)] hover:border-[var(--accent)]/50'
                }`}
              >
                <span>{emoji}</span>
                {count > 0 && <span>{count}</span>}
              </button>
            ))}
          </div>

          <div className="flex items-center gap-1.5">
            {!isSelf && (
              <button
                type="button"
                onClick={handleNotInterested}
                title={t('post.notInterestedTitle')}
                className="inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium text-[var(--text-muted)] hover:bg-[var(--surface-muted)] cursor-pointer transition"
              >
                <EyeOff className="w-3.5 h-3.5" />
                <span>{t('post.notInterested')}</span>
              </button>
            )}
            <button
              type="button"
              onClick={() => setShowComments((v) => !v)}
              className="inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-xs font-medium text-[var(--text-muted)] hover:bg-[var(--surface-muted)] cursor-pointer transition"
            >
              <MessageCircle className="w-3.5 h-3.5" />
              <span>
                {t('post.commentsBtn')} {comments.length > 0 ? `(${comments.length})` : ''}
              </span>
            </button>
          </div>
        </footer>

        {showComments && (
          <div className="mt-3 pt-3 border-t border-[var(--border)] space-y-2.5">
            {comments.map((c) => {
              const isCommentAuthor = c.author_pubkey === ownPubkey;
              const isEditingThis = editingCommentId === c.comment_id;
              const cReacts = comment_reactions[c.comment_id] || [];
              const cExtraLinks = (c.links || []).filter((l) => l.title && l.title !== l.url);

              return (
                <div
                  key={c.comment_id}
                  className="rounded-2xl bg-[var(--bg)] px-3.5 py-2.5 text-xs sm:text-sm space-y-2"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <span className="font-semibold truncate">
                        {c.author_name || shortPubkey(c.author_pubkey)}
                      </span>
                      <span className="text-[11px] text-[var(--text-muted)] shrink-0">
                        {formatRelativeTime(c.created_at)}
                        {c.updated_at && c.updated_at > c.created_at ? t('post.commentEdited') : ''}
                      </span>
                    </div>
                    {isCommentAuthor && !isEditingThis && (
                      <div className="flex items-center gap-1 shrink-0">
                        <button
                          type="button"
                          onClick={() => {
                            setEditingCommentId(c.comment_id);
                            setEditCommentText(c.content_text);
                          }}
                          title={t('post.editComment')}
                          className="p-1 rounded-lg text-[var(--text-muted)] hover:text-[var(--accent)] hover:bg-[var(--surface-muted)] cursor-pointer"
                        >
                          <Pencil className="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          disabled={deletingCommentId === c.comment_id}
                          onClick={() => handleDeleteComment(c.comment_id)}
                          title={t('post.deleteComment')}
                          className="p-1 rounded-lg text-[var(--text-muted)] hover:text-red-600 hover:bg-red-500/10 cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    )}
                  </div>

                  {isEditingThis ? (
                    <div className="space-y-2">
                      <textarea
                        value={editCommentText}
                        onChange={(e) => setEditCommentText(e.target.value)}
                        rows={2}
                        className="w-full rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-2 text-xs sm:text-sm outline-none focus:border-[var(--accent)]"
                      />
                      <div className="flex justify-end gap-1.5">
                        <button
                          type="button"
                          onClick={() => {
                            setEditingCommentId(null);
                            setEditCommentText('');
                          }}
                          className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-xs text-[var(--text-muted)] cursor-pointer"
                        >
                          {t('common.cancel')}
                        </button>
                        <button
                          type="button"
                          disabled={savingCommentEdit || !editCommentText.trim()}
                          onClick={() => handleSaveCommentEdit(c.comment_id)}
                          className="rounded-lg bg-[var(--accent)] text-white px-3 py-1 text-xs font-semibold cursor-pointer disabled:opacity-50"
                        >
                          {savingCommentEdit ? t('common.saving') : t('common.save')}
                        </button>
                      </div>
                    </div>
                  ) : (
                    c.content_text && <RichText text={c.content_text} className="block" />
                  )}

                  {cExtraLinks.length > 0 && (
                    <div className="space-y-1.5">
                      {cExtraLinks.map((link, idx) => (
                        <a
                          key={`${link.url}-${idx}`}
                          href={link.url}
                          target="_blank"
                          rel="noopener noreferrer"
                          className="flex items-center justify-between gap-2 rounded-xl border border-[var(--border)] bg-[var(--surface)] px-2.5 py-1.5 text-xs hover:border-[var(--accent)] transition"
                        >
                          <span className="truncate font-medium">{link.title}</span>
                          <ExternalLink className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
                        </a>
                      ))}
                    </div>
                  )}

                  {c.media && c.media.length > 0 && (
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      {c.media.map((m) => {
                        const src = `/api/media/${encodeURIComponent(m.media_id)}`;
                        if (m.media_type === 'video') {
                          return (
                            <div
                              key={m.media_id}
                              className="relative rounded-xl overflow-hidden border border-[var(--border)] bg-black"
                            >
                              <video
                                ref={(el) => {
                                  videoRefs.current[`c-${m.media_id}`] = el;
                                }}
                                src={src}
                                controls
                                playsInline
                                preload="metadata"
                                className="w-full max-h-[280px]"
                              />
                              <button
                                type="button"
                                onClick={() =>
                                  requestVideoFullscreen(videoRefs.current[`c-${m.media_id}`])
                                }
                                title={t('post.fullscreenTitle')}
                                className="inline-flex items-center gap-1 rounded-full bg-black/65 text-white px-2 py-0.5 text-[10px] font-medium absolute top-1.5 right-1.5 cursor-pointer"
                              >
                                <Maximize2 className="w-3 h-3" />
                                <span>{t('post.fullscreen')}</span>
                              </button>
                            </div>
                          );
                        }
                        return (
                          <button
                            key={m.media_id}
                            type="button"
                            onClick={() => setLightboxSrc(src)}
                            className="rounded-xl overflow-hidden border border-[var(--border)] bg-[var(--surface-muted)] cursor-zoom-in block w-full"
                          >
                            <img
                              src={src}
                              alt={m.file_name}
                              loading="lazy"
                              className="w-full max-h-[260px] object-cover"
                            />
                          </button>
                        );
                      })}
                    </div>
                  )}

                  <div className="flex flex-wrap items-center gap-1 pt-0.5">
                    {REACTION_EMOJIS.map((emoji) => {
                      const matched = cReacts.filter((r) => r.emoji === emoji && r.active);
                      const iReacted = matched.some((r) => r.author_pubkey === ownPubkey);
                      return (
                        <button
                          key={emoji}
                          type="button"
                          onClick={() => handleToggleCommentReaction(c.comment_id, emoji)}
                          className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium border transition cursor-pointer ${
                            iReacted
                              ? 'border-[var(--accent)] bg-[var(--accent)]/12 text-[var(--accent)]'
                              : 'border-[var(--border)] bg-[var(--surface)] text-[var(--text-muted)] hover:border-[var(--accent)]/50'
                          }`}
                        >
                          <span>{emoji}</span>
                          {matched.length > 0 && <span>{matched.length}</span>}
                        </button>
                      );
                    })}
                  </div>
                </div>
              );
            })}

            <form onSubmit={handleSubmitComment} className="space-y-2">
              {commentPreviews.length > 0 && (
                <div className="grid grid-cols-3 sm:grid-cols-4 gap-2">
                  {commentPreviews.map((p, idx) => (
                    <div
                      key={`${p.name}-${idx}`}
                      className="relative rounded-xl overflow-hidden border border-[var(--border)] bg-black/5 aspect-video"
                    >
                      {p.isVideo ? (
                        <video src={p.url} className="w-full h-full object-cover" muted />
                      ) : (
                        <img src={p.url} alt={p.name} className="w-full h-full object-cover" />
                      )}
                      <button
                        type="button"
                        onClick={() => removeCommentFile(idx)}
                        className="absolute top-1 right-1 w-5 h-5 rounded-full bg-black/65 text-white flex items-center justify-center cursor-pointer"
                      >
                        <X className="w-3 h-3" />
                      </button>
                    </div>
                  ))}
                </div>
              )}

              {commentError && (
                <p className="text-xs text-red-600 dark:text-red-400">{commentError}</p>
              )}

              {commentProgress !== null && (
                <div className="space-y-1">
                  <div className="flex justify-between text-[11px] text-[var(--text-muted)]">
                    <span>{t('post.commentUploading')}</span>
                    <span>{commentProgress}%</span>
                  </div>
                  <div className="h-1.5 rounded-full bg-[var(--surface-muted)] overflow-hidden">
                    <div
                      className="h-full bg-[var(--accent)] transition-all"
                      style={{ width: `${commentProgress}%` }}
                    />
                  </div>
                </div>
              )}

              <div className="flex flex-wrap items-center gap-1.5">
                <input
                  type="text"
                  value={commentText}
                  onChange={(e) => setCommentText(e.target.value)}
                  placeholder={t('post.commentPlaceholder')}
                  className="flex-1 min-w-[180px] rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3 py-2 text-xs sm:text-sm outline-none focus:border-[var(--accent)]"
                />
                <label
                  title={t('post.commentAttachPhoto')}
                  className="inline-flex items-center justify-center rounded-xl border border-[var(--border)] bg-[var(--bg)] px-2.5 py-2 text-xs text-[var(--text-muted)] hover:text-[var(--accent)] cursor-pointer transition"
                >
                  <ImagePlus className="w-4 h-4" />
                  <input
                    type="file"
                    accept="image/*"
                    multiple
                    onChange={(e) => {
                      handleSelectCommentFiles(e.target.files);
                      e.target.value = '';
                    }}
                    className="hidden"
                  />
                </label>
                <label
                  title={t('post.commentAttachVideo')}
                  className="inline-flex items-center justify-center rounded-xl border border-[var(--border)] bg-[var(--bg)] px-2.5 py-2 text-xs text-[var(--text-muted)] hover:text-[var(--accent)] cursor-pointer transition"
                >
                  <Video className="w-4 h-4" />
                  <input
                    type="file"
                    accept="video/*"
                    multiple
                    onChange={(e) => {
                      handleSelectCommentFiles(e.target.files);
                      e.target.value = '';
                    }}
                    className="hidden"
                  />
                </label>
                <button
                  type="submit"
                  disabled={submittingComment || (!commentText.trim() && commentFiles.length === 0)}
                  className="rounded-xl bg-[var(--accent)] text-white px-3.5 py-2 text-xs font-semibold disabled:opacity-50 cursor-pointer"
                >
                  {submittingComment ? t('post.sending') : t('post.send')}
                </button>
              </div>
            </form>
          </div>
        )}
      </article>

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
            alt={t('post.imagePreviewAlt')}
            className="max-w-full max-h-[90vh] rounded-2xl object-contain"
          />
        </div>
      )}
    </>
  );
};
