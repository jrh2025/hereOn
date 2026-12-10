import React, { useCallback, useEffect, useState } from 'react';
import {
  ArrowLeft,
  Briefcase,
  Cake,
  Heart,
  Link2,
  MapPin,
  MessageSquare,
  Phone,
  RefreshCw,
  User,
  Wifi,
  WifiOff,
} from 'lucide-react';
import { api } from '../api';
import { useI18n } from '../i18n';
import type { TranslationKey } from '../i18n';
import type { FeedItem, PeerWithStatus, ProfileDetails } from '../types';
import { Avatar } from './Avatar';
import { PostCard } from './PostCard';

interface Props {
  peerItem: PeerWithStatus;
  ownPubkey: string;
  refreshNonce?: number;
  onBack: () => void;
  onRefreshParent: () => void;
  onToast: (msg: string) => void;
  onOpenAuthor?: (pubkey: string) => void;
  onOpenChat?: (pubkey: string) => void;
}

type EditableTextFieldKey = Exclude<
  keyof ProfileDetails,
  'avatar_media_id' | 'cover_media_id'
>;

const PUBLIC_PROFILE_FIELDS: {
  key: EditableTextFieldKey;
  labelKey: TranslationKey;
  icon: React.FC<{ className?: string }>;
}[] = [
  { key: 'bio', labelKey: 'friendProfile.fieldBio', icon: User },
  { key: 'location', labelKey: 'friendProfile.fieldLocation', icon: MapPin },
  { key: 'birthday', labelKey: 'friendProfile.fieldBirthday', icon: Cake },
  { key: 'occupation', labelKey: 'friendProfile.fieldOccupation', icon: Briefcase },
  { key: 'interests', labelKey: 'friendProfile.fieldInterests', icon: Heart },
  { key: 'website', labelKey: 'friendProfile.fieldWebsite', icon: Link2 },
  { key: 'contact', labelKey: 'friendProfile.fieldContact', icon: Phone },
];

export const FriendProfilePanel: React.FC<Props> = ({
  peerItem,
  ownPubkey,
  refreshNonce = 0,
  onBack,
  onRefreshParent,
  onToast,
  onOpenAuthor,
  onOpenChat,
}) => {
  const { t, translateCircle } = useI18n();
  const { peer, status } = peerItem;
  const [posts, setPosts] = useState<FeedItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [syncing, setSyncing] = useState(false);

  const loadFriendFeed = useCallback(async () => {
    setLoading(true);
    try {
      const res = await api.getFeed({
        mode: 'chronological',
        bypass_rules: true,
        limit: 200,
        author_pubkey: peer.peer_pubkey,
      });
      setPosts(res.items);
    } catch {
      setPosts([]);
    } finally {
      setLoading(false);
    }
  }, [peer.peer_pubkey]);

  useEffect(() => {
    loadFriendFeed();
  }, [loadFriendFeed, refreshNonce]);

  const handleSyncNow = async () => {
    setSyncing(true);
    try {
      const st = await api.syncPeer(peer.peer_pubkey);
      onToast(
        st.online
          ? t('friendProfile.syncedToast', { name: peer.alias })
          : t('friendProfile.offlineToast', { name: peer.alias }),
      );
      onRefreshParent();
      await loadFriendFeed();
    } catch {
      onToast(t('friendProfile.offlineFallbackToast', { name: peer.alias }));
    } finally {
      setSyncing(false);
    }
  };

  const profile = peer.profile ?? null;
  const visibleProfileItems = profile
    ? PUBLIC_PROFILE_FIELDS.filter((f) => {
        const entry = profile[f.key];
        return entry && entry.visible && entry.value.trim().length > 0;
      })
    : [];

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <button
          type="button"
          onClick={onBack}
          className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3.5 py-2 text-xs font-semibold hover:bg-[var(--surface-muted)] cursor-pointer transition"
        >
          <ArrowLeft className="w-4 h-4" />
          <span>{t('friendProfile.back')}</span>
        </button>

        <div className="flex items-center gap-2">
          {onOpenChat && (
            <button
              type="button"
              onClick={() => onOpenChat(peer.peer_pubkey)}
              className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--accent)] text-[var(--accent)] bg-[var(--accent)]/10 hover:bg-[var(--accent)]/15 px-3.5 py-2 text-xs font-semibold cursor-pointer transition"
            >
              <MessageSquare className="w-3.5 h-3.5" />
              <span>{t('friendProfile.sendDm')}</span>
            </button>
          )}
          <button
            type="button"
            disabled={syncing}
            onClick={handleSyncNow}
            className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-60 transition"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${syncing ? 'animate-spin' : ''}`} />
            <span>{syncing ? t('friendProfile.syncing') : t('friendProfile.syncBtn')}</span>
          </button>
        </div>
      </div>

      {/* 好友封面、頭像與公開「關於我」資料 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] overflow-hidden">
        <div className="h-32 sm:h-40 bg-gradient-to-r from-sky-500/20 via-[var(--accent)]/20 to-emerald-500/20">
          {profile?.cover_media_id && (
            <img
              src={`/api/media/${encodeURIComponent(profile.cover_media_id)}`}
              alt={t('friendProfile.coverAlt', { name: peer.alias })}
              className="w-full h-full object-cover"
            />
          )}
        </div>

        <div className="p-5 space-y-4">
          <div className="flex items-end gap-3.5 -mt-12 sm:-mt-14">
            <Avatar
              name={peer.alias}
              avatarMediaId={profile?.avatar_media_id}
              sizeClass="w-20 h-20 border-4 border-[var(--surface)] shadow-sm"
              textClass="text-2xl"
            />
            <div className="min-w-0 flex-1 pt-10">
              <div className="flex flex-wrap items-center gap-2">
                <h1 className="font-bold text-lg truncate">{peer.alias}</h1>
                {status.online ? (
                  <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2.5 py-0.5 text-[11px] font-medium text-emerald-700 dark:text-emerald-300">
                    <Wifi className="w-3 h-3" />
                    {t('common.online')}
                  </span>
                ) : (
                  <span className="inline-flex items-center gap-1 rounded-full bg-[var(--surface-muted)] px-2.5 py-0.5 text-[11px] text-[var(--text-muted)]">
                    <WifiOff className="w-3 h-3" />
                    {t('common.offline')}
                  </span>
                )}
              </div>

              {peer.circles.length > 0 && (
                <div className="flex flex-wrap gap-1.5 mt-1.5">
                  {peer.circles.map((c) => (
                    <span
                      key={c}
                      className="rounded-full border border-[var(--border)] px-2.5 py-0.5 text-[11px] text-[var(--text-muted)]"
                    >
                      {translateCircle(c)}
                    </span>
                  ))}
                </div>
              )}
            </div>
          </div>

          <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-4 space-y-2.5">
            <h2 className="text-xs font-bold text-[var(--text-muted)]">
              {t('friendProfile.aboutTitle', { name: peer.alias })}
            </h2>
            {visibleProfileItems.length === 0 ? (
              <p className="text-xs text-[var(--text-muted)]">
                {t('friendProfile.noPublicInfo')}
              </p>
            ) : (
              <div className="space-y-2.5">
                {visibleProfileItems.map((cfg) => {
                  const Icon = cfg.icon;
                  const val = profile![cfg.key].value.trim();
                  return (
                    <div key={cfg.key} className="flex items-start gap-2.5 text-sm">
                      <Icon className="w-4 h-4 text-[var(--accent)] mt-0.5 shrink-0" />
                      <div className="min-w-0">
                        <p className="text-[11px] font-medium text-[var(--text-muted)]">
                          {t(cfg.labelKey)}
                        </p>
                        {cfg.key === 'website' && /^https?:\/\//i.test(val) ? (
                          <a
                            href={val}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-[var(--accent)] underline break-all"
                          >
                            {val}
                          </a>
                        ) : (
                          <p className="whitespace-pre-wrap break-words">{val}</p>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      </section>

      {/* 該好友的所有貼文清單 */}
      <section className="space-y-3">
        <div className="flex items-center justify-between px-1">
          <h2 className="font-bold text-base">
            {t('friendProfile.postsTitle', { name: peer.alias, count: posts.length })}
          </h2>
        </div>

        {loading ? (
          <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-8 text-center text-xs text-[var(--text-muted)]">
            {t('friendProfile.loadingPosts', { name: peer.alias })}
          </div>
        ) : posts.length === 0 ? (
          <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-8 text-center space-y-2">
            <p className="text-sm font-semibold">
              {t('friendProfile.noPostsTitle', { name: peer.alias })}
            </p>
            <p className="text-xs text-[var(--text-muted)]">
              {t('friendProfile.noPostsDesc')}
            </p>
          </div>
        ) : (
          <div className="space-y-4">
            {posts.map((item) => (
              <PostCard
                key={item.post.post_id}
                item={item}
                ownPubkey={ownPubkey}
                onRefresh={() => {
                  onRefreshParent();
                  loadFriendFeed();
                }}
                onOpenAuthor={onOpenAuthor}
              />
            ))}
          </div>
        )}
      </section>
    </div>
  );
};
