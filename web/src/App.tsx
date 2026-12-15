import React, { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Clock,
  Home,
  LogOut,
  MessageSquare,
  PenSquare,
  Plus,
  RefreshCw,
  Search,
  Settings,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  User,
  Users,
  Wifi,
  X,
} from 'lucide-react';
import { api } from './api';
import { initAiBridge } from './aiBridge';
import { useI18n } from './i18n';
import { Avatar } from './components/Avatar';
import { Composer } from './components/Composer';
import { OnboardingHub } from './components/OnboardingHub';
import { PostCard } from './components/PostCard';
import { SandboxDemoFeed } from './components/SandboxDemoFeed';
import { UnlockScreen } from './components/UnlockScreen';
import { useNodeEvents } from './hooks/useNodeEvents';
import { markManualLogout } from './mobileBridge';
import {
  getSandboxPreference,
  isOnboardingDismissed,
  setOnboardingDismissed,
  setSandboxPreference,
  shouldShowSandbox,
  type SandboxPreference,
} from './onboarding';

const AboutMePanel = lazy(() =>
  import('./components/AboutMePanel').then((m) => ({ default: m.AboutMePanel })),
);
const FriendProfilePanel = lazy(() =>
  import('./components/FriendProfilePanel').then((m) => ({ default: m.FriendProfilePanel })),
);
const MessagesPanel = lazy(() =>
  import('./components/MessagesPanel').then((m) => ({ default: m.MessagesPanel })),
);
const PeersPanel = lazy(() =>
  import('./components/PeersPanel').then((m) => ({ default: m.PeersPanel })),
);
const RecommendTuner = lazy(() =>
  import('./components/RecommendTuner').then((m) => ({ default: m.RecommendTuner })),
);
const RulesPanel = lazy(() =>
  import('./components/RulesPanel').then((m) => ({ default: m.RulesPanel })),
);
const SearchPanel = lazy(() =>
  import('./components/SearchPanel').then((m) => ({ default: m.SearchPanel })),
);
const SettingsPanel = lazy(() =>
  import('./components/SettingsPanel').then((m) => ({ default: m.SettingsPanel })),
);
import type {
  Circle,
  FeedResult,
  FilterRule,
  NodeStatus,
  PeerWithStatus,
} from './types';

type Tab = 'feed' | 'messages' | 'search' | 'peers' | 'about' | 'settings';

export function App() {
  const { t, translateCircle } = useI18n();
  const [status, setStatus] = useState<NodeStatus | null>(null);
  const [loadingStatus, setLoadingStatus] = useState(true);
  const [tab, setTab] = useState<Tab>('feed');
  const [viewingFriendPubkey, setViewingFriendPubkey] = useState<string | null>(null);
  const [activeChatPeer, setActiveChatPeer] = useState<string | null>(null);
  const [unreadDmCount, setUnreadDmCount] = useState(0);
  const [refreshing, setRefreshing] = useState(false);
  const [refreshNonce, setRefreshNonce] = useState(0);
  const [pullDistance, setPullDistance] = useState(0);
  const pullStartYRef = useRef<number | null>(null);
  const [selectedCircle, setSelectedCircle] = useState<string>('全部');
  const [feedMode, setFeedMode] = useState<'recommended' | 'chronological'>('recommended');
  const [showTuner, setShowTuner] = useState(false);
  const [bypassRules, setBypassRules] = useState(false);
  const [showMobileRules, setShowMobileRules] = useState(false);
  const [mobileComposeOpen, setMobileComposeOpen] = useState(false);
  const [composeInitialText, setComposeInitialText] = useState('');
  const [onboardingDismissed, setOnboardingDismissedState] = useState(() => isOnboardingDismissed());
  const [sandboxPref, setSandboxPrefState] = useState<SandboxPreference>(() =>
    getSandboxPreference(),
  );
  const [selectedInterests, setSelectedInterests] = useState<string[]>([]);
  const desktopComposerRef = useRef<HTMLDivElement | null>(null);
  const [initialInvite, setInitialInvite] = useState<{ ticket: string; name?: string } | null>(null);

  const [feed, setFeed] = useState<FeedResult>({
    items: [],
    filtered_out_count: 0,
    rules_active: false,
  });
  const [circles, setCircles] = useState<Circle[]>([]);
  const [peers, setPeers] = useState<PeerWithStatus[]>([]);
  const [rules, setRules] = useState<FilterRule[]>([]);
  const [newCircleName, setNewCircleName] = useState('');
  const [toast, setToast] = useState<string | null>(null);

  const [darkMode, setDarkMode] = useState<boolean>(() => {
    return localStorage.getItem('hereon_dark') === '1';
  });
  const [fontScale, setFontScale] = useState<number>(() => {
    const saved = Number(localStorage.getItem('hereon_font_scale'));
    return Number.isFinite(saved) && saved >= 0.8 ? saved : 1;
  });

  useEffect(() => {
    document.documentElement.classList.toggle('dark', darkMode);
    localStorage.setItem('hereon_dark', darkMode ? '1' : '0');
  }, [darkMode]);

  useEffect(() => {
    document.documentElement.style.setProperty('--font-scale', String(fontScale));
    localStorage.setItem('hereon_font_scale', String(fontScale));
  }, [fontScale]);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    setTimeout(() => {
      setToast((prev) => (prev === msg ? null : prev));
    }, 3400);
  }, []);

  const refreshStatus = useCallback(async () => {
    try {
      const s = await api.getStatus();
      setStatus(s);
    } finally {
      setLoadingStatus(false);
    }
  }, []);

  const refreshUnreadDm = useCallback(async () => {
    if (!status?.unlocked) return;
    try {
      const list = await api.listConversations();
      setUnreadDmCount(list.reduce((sum, item) => sum + item.unread_count, 0));
    } catch {
      // 忽略私訊清單背景讀取失敗
    }
  }, [status?.unlocked]);

  const refreshData = useCallback(async () => {
    if (!status?.unlocked) return;
    const [feedRes, circlesRes, peersRes, rulesRes, convsRes, recProfile] = await Promise.all([
      api.getFeed({
        circle: selectedCircle,
        include_self: true,
        bypass_rules: bypassRules,
        mode: feedMode,
        limit: 120,
      }),
      api.listCircles(),
      api.listPeers(),
      api.listFilters(),
      api.listConversations().catch(() => []),
      api.getRecommendProfile().catch(() => null),
    ]);
    setFeed(feedRes);
    setCircles(circlesRes);
    setPeers(peersRes);
    setRules(rulesRes);
    setUnreadDmCount(convsRes.reduce((sum, item) => sum + item.unread_count, 0));
    if (recProfile) {
      setSelectedInterests(recProfile.interests.map((i) => i.keyword));
    }
  }, [status?.unlocked, selectedCircle, bypassRules, feedMode]);

  useEffect(() => {
    refreshStatus();
    const qs = new URLSearchParams(window.location.search);
    const reqTab = qs.get('tab');
    const reqPeer = qs.get('peer');
    const addTicket = qs.get('add_ticket');
    const addName = qs.get('add_name') || undefined;
    if (addTicket) {
      setInitialInvite({ ticket: addTicket, name: addName });
      setTab('peers');
      window.history.replaceState({}, '', '/');
    } else if (
      reqTab === 'feed' ||
      reqTab === 'messages' ||
      reqTab === 'search' ||
      reqTab === 'peers' ||
      reqTab === 'about' ||
      reqTab === 'settings'
    ) {
      setTab(reqTab);
      if (reqTab === 'messages' && reqPeer) {
        setActiveChatPeer(reqPeer);
      }
      window.history.replaceState({}, '', '/');
    }
  }, [refreshStatus]);

  useEffect(() => {
    if (status?.unlocked) {
      refreshData().catch(() => {});
      initAiBridge({
        onNavigateTab: setTab,
        onSetFeedMode: setFeedMode,
        onRefresh: () => {
          refreshData().catch(() => {});
        },
      });
    }
  }, [status?.unlocked, refreshData]);

  const handleBumpNonce = useCallback(() => {
    setRefreshNonce((n) => n + 1);
  }, []);

  // 訂閱後端 SSE 即時事件，並於視窗或 App 回到前景時喚醒 P2P 重連
  useNodeEvents({
    unlocked: Boolean(status?.unlocked),
    onRefreshData: refreshData,
    onRefreshUnreadDm: refreshUnreadDm,
    onBumpNonce: handleBumpNonce,
    onToast: showToast,
  });

  const handleManualRefresh = useCallback(async () => {
    if (refreshing) return;
    setRefreshing(true);
    try {
      const res = await api.reconnectPeers().catch(() => ({ synced_peers: 0 }));
      await Promise.all([refreshStatus(), refreshData()]);
      setRefreshNonce((n) => n + 1);
      showToast(
        res.synced_peers > 0
          ? t('toast.refreshedSynced', { count: res.synced_peers })
          : t('toast.refreshed'),
      );
    } catch {
      showToast(t('toast.refreshFailed'));
    } finally {
      setRefreshing(false);
    }
  }, [refreshing, refreshStatus, refreshData, showToast, t]);

  const handleLogout = useCallback(async () => {
    markManualLogout(true);
    await api.lockIdentity().catch(() => {});
    setViewingFriendPubkey(null);
    setStatus((prev) => (prev ? { ...prev, unlocked: false } : prev));
  }, []);

  const handleOpenAuthor = useCallback(
    (pubkey: string) => {
      if (status?.identity?.pubkey && pubkey === status.identity.pubkey) {
        setViewingFriendPubkey(null);
        setTab('about');
      } else {
        setViewingFriendPubkey(pubkey);
      }
    },
    [status?.identity?.pubkey],
  );

  const handleCreateCircle = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newCircleName.trim()) return;
    try {
      await api.createCircle(newCircleName.trim());
      setNewCircleName('');
      refreshData();
    } catch (err) {
      showToast(err instanceof Error ? err.message : t('circle.createFailed'));
    }
  };

  const handleUnlocked = useCallback((next: NodeStatus) => {
    setStatus(next);
  }, []);

  const avatarMap = useMemo(() => {
    const map: Record<string, string | undefined> = {};
    if (status?.identity?.pubkey) {
      map[status.identity.pubkey] = status.identity.profile?.avatar_media_id ?? undefined;
    }
    for (const p of peers) {
      if (p.peer.profile?.avatar_media_id) {
        map[p.peer.peer_pubkey] = p.peer.profile.avatar_media_id;
      }
    }
    return map;
  }, [status?.identity, peers]);

  if (loadingStatus) {
    return (
      <div className="min-h-screen flex items-center justify-center text-sm text-[var(--text-muted)]">
        {t('app.connecting')}
      </div>
    );
  }

  if (!status || !status.unlocked || !status.identity) {
    return (
      <UnlockScreen
        hasIdentity={status?.has_identity ?? false}
        recovery={status?.recovery}
        onUnlocked={handleUnlocked}
        onResetIdentity={(next) => setStatus(next)}
      />
    );
  }

  const acceptedPeers = peers.filter((p) => p.peer.relationship === 'accepted');
  const incomingCount = peers.filter((p) => p.peer.relationship === 'incoming_pending').length;
  const onlinePeers = acceptedPeers.filter((p) => p.status.online);
  const circleTabs = ['全部', '__self__', ...circles.map((c) => c.name)];
  const hasOwnPost = feed.items.some((item) => item.post.author_pubkey === status.identity?.pubkey);
  const hasProfileUpdated = Boolean(
    status.identity.bio?.trim() ||
      status.identity.profile?.bio?.value?.trim() ||
      status.identity.profile?.interests?.value?.trim() ||
      status.identity.profile?.avatar_media_id,
  );
  const showOnboardingHub = acceptedPeers.length === 0 && !onboardingDismissed;
  const showSandboxDemo = shouldShowSandbox(sandboxPref, acceptedPeers.length, feed.items.length);

  const handleUseOnboardingTemplate = (templateText: string) => {
    setComposeInitialText(templateText);
    if (window.innerWidth < 640) {
      setMobileComposeOpen(true);
    } else {
      desktopComposerRef.current?.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }
  };

  const handleDismissOnboarding = () => {
    setOnboardingDismissed(true);
    setOnboardingDismissedState(true);
    if (sandboxPref === 'auto') {
      setSandboxPreference('off');
      setSandboxPrefState('off');
    }
  };

  const handleToggleSandbox = () => {
    const nextPref: SandboxPreference = showSandboxDemo ? 'off' : 'on';
    setSandboxPreference(nextPref);
    setSandboxPrefState(nextPref);
  };

  const handleReopenOnboarding = () => {
    setOnboardingDismissed(false);
    setOnboardingDismissedState(false);
    setSandboxPreference('on');
    setSandboxPrefState('on');
    setViewingFriendPubkey(null);
    setTab('feed');
  };

  const circleLabel = (name: string) => translateCircle(name);

  const handleTouchStart = (e: React.TouchEvent) => {
    if (window.scrollY <= 0 && !mobileComposeOpen && !refreshing && e.touches.length === 1) {
      pullStartYRef.current = e.touches[0].clientY;
    } else {
      pullStartYRef.current = null;
    }
  };

  const handleTouchMove = (e: React.TouchEvent) => {
    if (pullStartYRef.current === null) return;
    if (window.scrollY > 0) {
      pullStartYRef.current = null;
      setPullDistance(0);
      return;
    }
    const delta = e.touches[0].clientY - pullStartYRef.current;
    if (delta > 0) {
      setPullDistance(Math.min(delta * 0.5, 96));
    } else {
      setPullDistance(0);
    }
  };

  const handleTouchEnd = () => {
    if (pullStartYRef.current !== null && pullDistance >= 68 && !refreshing) {
      void handleManualRefresh();
    }
    pullStartYRef.current = null;
    setPullDistance(0);
  };

  return (
    <div
      className="min-h-screen bg-[var(--bg)] pb-24 lg:pb-8"
      onTouchStart={handleTouchStart}
      onTouchMove={handleTouchMove}
      onTouchEnd={handleTouchEnd}
    >
      {/* 頂部無演算法透明狀態列 */}
      <header className="sticky top-0 z-30 border-b border-[var(--border)] bg-[var(--surface)]/92 backdrop-blur-md">
        <div className="max-w-6xl mx-auto px-4 h-14 flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-8 h-8 rounded-xl bg-[var(--accent)] text-white flex items-center justify-center shrink-0">
              <ShieldCheck className="w-5 h-5" />
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <span className="font-bold text-base tracking-tight">{t('app.name')}</span>
                <span className="hidden sm:inline-flex items-center gap-1 rounded-full bg-[var(--surface-muted)] px-2.5 py-0.5 text-[11px] font-medium text-[var(--text-muted)]">
                  <Clock className="w-3 h-3 text-[var(--accent)]" />
                  {t('app.tagline')}
                </span>
              </div>
            </div>
          </div>

          <div className="flex items-center gap-1.5 sm:gap-2 shrink-0">
            <span
              className={`hidden sm:inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium ${
                status.settings.cache_peer_posts
                  ? 'bg-amber-500/12 text-amber-700 dark:text-amber-300'
                  : 'bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
              }`}
            >
              {status.settings.cache_peer_posts
                ? t('app.modeOfflineReadable')
                : t('app.modeEphemeral')}
            </span>
            <button
              type="button"
              onClick={() => {
                setViewingFriendPubkey(null);
                setTab('search');
              }}
              title={t('nav.searchTitle')}
              className={`lg:hidden inline-flex items-center gap-1 rounded-xl border px-2.5 py-1.5 text-xs font-medium cursor-pointer transition ${
                tab === 'search' && !viewingFriendPubkey
                  ? 'border-[var(--accent)] bg-[var(--accent)]/12 text-[var(--accent)]'
                  : 'border-[var(--border)] hover:bg-[var(--surface-muted)]'
              }`}
            >
              <Search className="w-4 h-4" />
            </button>
            <button
              type="button"
              onClick={() => {
                setViewingFriendPubkey(null);
                setTab('about');
              }}
              title={t('nav.aboutTitle')}
              className={`inline-flex items-center gap-1.5 rounded-xl border px-2 py-1 text-xs font-medium cursor-pointer transition ${
                tab === 'about' && !viewingFriendPubkey
                  ? 'border-[var(--accent)] bg-[var(--accent)]/12 text-[var(--accent)]'
                  : 'border-[var(--border)] hover:bg-[var(--surface-muted)]'
              }`}
            >
              <Avatar
                name={status.identity.display_name}
                avatarMediaId={status.identity.profile?.avatar_media_id}
                sizeClass="w-5 h-5"
                textClass="text-[10px]"
                className="rounded-lg"
              />
              <span className="hidden sm:inline">{t('nav.about')}</span>
            </button>
            <button
              type="button"
              disabled={refreshing}
              onClick={handleManualRefresh}
              title={t('nav.refreshTitle')}
              className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] px-2.5 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer disabled:opacity-60 transition"
            >
              <RefreshCw className={`w-4 h-4 ${refreshing ? 'animate-spin text-[var(--accent)]' : ''}`} />
              <span className="hidden md:inline">{refreshing ? t('nav.refreshing') : t('nav.refresh')}</span>
            </button>
            <button
              type="button"
              onClick={handleLogout}
              title={t('nav.logoutTitle')}
              className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] px-2.5 py-1.5 text-xs font-medium text-red-600 dark:text-red-400 hover:bg-red-500/10 cursor-pointer transition"
            >
              <LogOut className="w-4 h-4" />
              <span className="hidden sm:inline">{t('nav.logout')}</span>
            </button>
          </div>
        </div>
      </header>

      {/* 手機下拉重新整理視覺提示 */}
      {pullDistance > 16 && (
        <div
          className="lg:hidden flex items-center justify-center overflow-hidden transition-all"
          style={{ height: `${Math.round(pullDistance)}px` }}
        >
          <span className="inline-flex items-center gap-1.5 rounded-full bg-[var(--surface)] border border-[var(--border)] px-3 py-1 text-xs font-medium text-[var(--text-muted)] shadow-xs">
            <RefreshCw
              className={`w-3.5 h-3.5 ${
                pullDistance >= 68 ? 'text-[var(--accent)] animate-spin' : ''
              }`}
            />
            {pullDistance >= 68 ? t('feed.pullRelease') : t('feed.pullMore')}
          </span>
        </div>
      )}

      {/* 桌面三欄／手機單欄主體 */}
      <div className="max-w-6xl mx-auto px-3 sm:px-4 pt-4 grid grid-cols-1 lg:grid-cols-12 gap-5">
        {/* 左側欄（桌面顯示） */}
        <aside className="hidden lg:block lg:col-span-3 space-y-4">
          <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4 space-y-2">
            <button
              type="button"
              onClick={() => {
                setViewingFriendPubkey(null);
                setTab('about');
              }}
              className="w-full text-left px-2 pb-2.5 mb-2 border-b border-[var(--border)] hover:opacity-80 cursor-pointer transition flex items-center gap-2.5"
            >
              <Avatar
                name={status.identity.display_name}
                avatarMediaId={status.identity.profile?.avatar_media_id}
                sizeClass="w-10 h-10"
                textClass="text-sm"
              />
              <div className="min-w-0 flex-1">
                <p className="font-bold text-sm truncate">{status.identity.display_name}</p>
                <p className="text-[11px] text-[var(--accent)] mt-0.5 truncate">{t('nav.editAboutHint')}</p>
              </div>
            </button>

            {(
              [
                { id: 'feed', label: t('nav.feed'), icon: Home, badge: 0 },
                { id: 'messages', label: t('nav.messages'), icon: MessageSquare, badge: unreadDmCount },
                { id: 'search', label: t('nav.search'), icon: Search, badge: 0 },
                {
                  id: 'peers',
                  label: t('nav.peers', { count: acceptedPeers.length }),
                  icon: Users,
                  badge: incomingCount,
                },
                { id: 'about', label: t('nav.about'), icon: User, badge: 0 },
                { id: 'settings', label: t('nav.settings'), icon: Settings, badge: 0 },
              ] as const
            ).map((nav) => {
              const Icon = nav.icon;
              const active = !viewingFriendPubkey && tab === nav.id;
              return (
                <button
                  key={nav.id}
                  type="button"
                  data-testid={`nav-desktop-${nav.id}`}
                  onClick={() => {
                    setViewingFriendPubkey(null);
                    setTab(nav.id);
                  }}
                  className={`w-full flex items-center justify-between gap-2.5 rounded-2xl px-3.5 py-2.5 text-sm font-medium cursor-pointer transition ${
                    active
                      ? 'bg-[var(--accent)] text-white shadow-2xs'
                      : 'hover:bg-[var(--surface-muted)] text-[var(--text)]'
                  }`}
                >
                  <span className="flex items-center gap-2.5">
                    <Icon className="w-4 h-4" />
                    <span>{nav.label}</span>
                  </span>
                  {nav.badge > 0 && (
                    <span className="rounded-full bg-red-500 text-white text-[11px] font-bold px-2 py-0.5 leading-none">
                      {nav.badge}
                    </span>
                  )}
                </button>
              );
            })}
          </div>

          {/* 好友分類管理 */}
          <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4 space-y-2.5">
            <h3 className="font-bold text-sm px-1">{t('circle.sectionTitle')}</h3>
            <div className="space-y-1">
              {circleTabs.map((c) => (
                <button
                  key={c}
                  type="button"
                  onClick={() => {
                    setViewingFriendPubkey(null);
                    setSelectedCircle(c);
                    setTab('feed');
                  }}
                  className={`w-full text-left rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer transition ${
                    selectedCircle === c && tab === 'feed'
                      ? 'bg-[var(--accent)]/12 text-[var(--accent)] font-bold'
                      : 'hover:bg-[var(--surface-muted)] text-[var(--text-muted)]'
                  }`}
                >
                  {circleLabel(c)}
                </button>
              ))}
            </div>
            <form onSubmit={handleCreateCircle} className="flex gap-1.5 pt-1">
              <input
                type="text"
                value={newCircleName}
                onChange={(e) => setNewCircleName(e.target.value)}
                placeholder={t('circle.newPlaceholder')}
                className="flex-1 min-w-0 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs outline-none"
              />
              <button
                type="submit"
                className="rounded-xl border border-[var(--border)] px-2 py-1.5 hover:bg-[var(--surface-muted)] cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
              </button>
            </form>
          </div>
        </aside>

        {/* 中央主視窗 */}
        <main className="lg:col-span-6 space-y-4">
          {viewingFriendPubkey ? (
            (() => {
              const targetPeer = peers.find((p) => p.peer.peer_pubkey === viewingFriendPubkey);
              if (!targetPeer) {
                return (
                  <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-8 text-center space-y-3">
                    <p className="text-sm font-semibold">{t('feed.friendNotFound')}</p>
                    <button
                      type="button"
                      onClick={() => setViewingFriendPubkey(null)}
                      className="rounded-xl bg-[var(--accent)] text-white px-4 py-2 text-xs font-semibold cursor-pointer"
                    >
                      {t('common.back')}
                    </button>
                  </div>
                );
              }
              return (
                <Suspense
                  fallback={
                    <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-6 text-center text-xs text-[var(--text-muted)]">
                      {t('common.loading')}
                    </div>
                  }
                >
                  <FriendProfilePanel
                    peerItem={targetPeer}
                    ownPubkey={status.identity!.pubkey}
                    refreshNonce={refreshNonce}
                    onBack={() => setViewingFriendPubkey(null)}
                    onRefreshParent={refreshData}
                    onToast={showToast}
                    onOpenAuthor={handleOpenAuthor}
                    onOpenChat={(pk) => {
                      setViewingFriendPubkey(null);
                      setActiveChatPeer(pk);
                      setTab('messages');
                    }}
                  />
                </Suspense>
              );
            })()
          ) : (
            <>
              {tab === 'feed' && (
            <>
              {/* 手機版分圈橫向膠囊列 + 規則快捷 */}
              <div className="lg:hidden flex items-center gap-2 overflow-x-auto no-scrollbar pb-1">
                {circleTabs.map((c) => (
                  <button
                    key={c}
                    type="button"
                    onClick={() => setSelectedCircle(c)}
                    className={`shrink-0 rounded-full px-3.5 py-1.5 text-xs font-medium border cursor-pointer transition ${
                      selectedCircle === c
                        ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                        : 'border-[var(--border)] bg-[var(--surface)] text-[var(--text-muted)]'
                    }`}
                  >
                    {circleLabel(c)}
                  </button>
                ))}
                <button
                  type="button"
                  onClick={() => setShowMobileRules((v) => !v)}
                  className="shrink-0 inline-flex items-center gap-1 rounded-full px-3 py-1.5 text-xs font-medium border border-[var(--border)] bg-[var(--surface)] cursor-pointer"
                >
                  <SlidersHorizontal className="w-3.5 h-3.5 text-[var(--accent)]" />
                  {t('feed.rulesBtn')}
                </button>
              </div>

              {showMobileRules && (
                <div className="lg:hidden">
                  <Suspense fallback={null}>
                    <RulesPanel
                      rules={rules}
                      bypassRules={bypassRules}
                      filteredOutCount={feed.filtered_out_count}
                      onToggleBypass={() => setBypassRules((v) => !v)}
                      onChanged={refreshData}
                    />
                  </Suspense>
                </div>
              )}

              {/* 在線好友快捷列 */}
              {acceptedPeers.length > 0 && (
                <div className="rounded-2xl border border-[var(--border)] bg-[var(--surface)] px-3.5 py-2.5 flex items-center justify-between gap-2 overflow-x-auto no-scrollbar">
                  <div className="flex items-center gap-2 text-xs shrink-0">
                    <Wifi className="w-3.5 h-3.5 text-emerald-600" />
                    <span className="font-medium">
                      {t('feed.onlineFriends', {
                        online: onlinePeers.length,
                        total: acceptedPeers.length,
                      })}
                    </span>
                  </div>
                  <div className="flex items-center gap-1.5 overflow-x-auto no-scrollbar">
                    {acceptedPeers.map((item) => (
                      <button
                        key={item.peer.peer_pubkey}
                        type="button"
                        onClick={() => setViewingFriendPubkey(item.peer.peer_pubkey)}
                        title={t('feed.viewFriendTitle', { name: item.peer.alias })}
                        className={`shrink-0 inline-flex items-center gap-1.5 rounded-full pl-1.5 pr-2.5 py-0.5 text-[11px] border cursor-pointer hover:border-[var(--accent)] transition ${
                          item.status.online
                            ? 'border-emerald-500/40 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300'
                            : 'border-[var(--border)] text-[var(--text-muted)]'
                        }`}
                      >
                        <Avatar
                          name={item.peer.alias}
                          avatarMediaId={item.peer.profile?.avatar_media_id}
                          sizeClass="w-5 h-5"
                          textClass="text-[10px]"
                          className="rounded-full"
                        />
                        <span
                          className={`w-1.5 h-1.5 rounded-full ${
                            item.status.online ? 'bg-emerald-500' : 'bg-stone-400'
                          }`}
                        />
                        {item.peer.alias}
                      </button>
                    ))}
                  </div>
                </div>
              )}

              {/* 動態排序模式切換 + 調整推薦喜好 */}
              <div className="rounded-2xl border border-[var(--border)] bg-[var(--surface)] p-2.5 flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    data-testid="feed-mode-recommended"
                    onClick={() => setFeedMode('recommended')}
                    className={`inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-semibold transition cursor-pointer ${
                      feedMode === 'recommended'
                        ? 'bg-[var(--accent)] text-white'
                        : 'text-[var(--text-muted)] hover:bg-[var(--surface-muted)]'
                    }`}
                  >
                    <Sparkles className="w-3.5 h-3.5" />
                    <span>{t('feed.modeRecommended')}</span>
                  </button>
                  <button
                    type="button"
                    data-testid="feed-mode-chronological"
                    onClick={() => setFeedMode('chronological')}
                    className={`inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-semibold transition cursor-pointer ${
                      feedMode === 'chronological'
                        ? 'bg-[var(--accent)] text-white'
                        : 'text-[var(--text-muted)] hover:bg-[var(--surface-muted)]'
                    }`}
                  >
                    <Clock className="w-3.5 h-3.5" />
                    <span>{t('feed.modeChronological')}</span>
                  </button>
                </div>
                <button
                  type="button"
                  onClick={() => setShowTuner((v) => !v)}
                  className={`inline-flex items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-medium cursor-pointer transition ${
                    showTuner
                      ? 'border-[var(--accent)] bg-[var(--accent)]/12 text-[var(--accent)]'
                      : 'border-[var(--border)] text-[var(--text-muted)] hover:bg-[var(--surface-muted)]'
                  }`}
                >
                  <SlidersHorizontal className="w-3.5 h-3.5" />
                  <span>{showTuner ? t('feed.tunerClose') : t('feed.tunerOpen')}</span>
                </button>
              </div>

              {showTuner && (
                <Suspense fallback={null}>
                  <RecommendTuner
                    settings={status.settings}
                    onSettingsUpdated={(next) => {
                      setStatus((prev) => (prev ? { ...prev, settings: next } : prev));
                      refreshData().catch(() => {});
                    }}
                    onChanged={() => refreshData().catch(() => {})}
                    onToast={showToast}
                  />
                </Suspense>
              )}

              {/* 桌面端常駐發文器 */}
              <div ref={desktopComposerRef} className="hidden sm:block">
                <Composer
                  initialText={composeInitialText}
                  onConsumeInitialText={() => setComposeInitialText('')}
                  onPublished={refreshData}
                />
              </div>

              {/* 首次使用無好友時的動態牆新手啟動台 */}
              {showOnboardingHub && (
                <OnboardingHub
                  hasOwnPost={hasOwnPost}
                  hasProfileUpdated={hasProfileUpdated}
                  acceptedPeerCount={acceptedPeers.length}
                  selectedInterests={selectedInterests}
                  sandboxVisible={showSandboxDemo}
                  onUseTemplate={handleUseOnboardingTemplate}
                  onInterestAdded={(kw) => {
                    setSelectedInterests((prev) => (prev.includes(kw) ? prev : [kw, ...prev]));
                  }}
                  onOpenAbout={() => {
                    setViewingFriendPubkey(null);
                    setTab('about');
                  }}
                  onOpenPeers={() => {
                    setViewingFriendPubkey(null);
                    setTab('peers');
                  }}
                  onToggleSandbox={handleToggleSandbox}
                  onDismiss={handleDismissOnboarding}
                  onToast={showToast}
                />
              )}

              {/* 過濾提示 */}
              {feed.filtered_out_count > 0 && !bypassRules && (
                <div className="rounded-2xl border border-amber-300/60 bg-amber-500/10 px-4 py-2.5 text-xs flex items-center justify-between gap-2">
                  <span>{t('feed.filteredNotice', { count: feed.filtered_out_count })}</span>
                  <button
                    type="button"
                    onClick={() => setBypassRules(true)}
                    className="font-semibold text-[var(--accent)] underline cursor-pointer shrink-0"
                  >
                    {t('feed.showAll')}
                  </button>
                </div>
              )}

              {/* 貼文動態 */}
              {feed.items.length === 0 ? (
                showSandboxDemo ? null : (
                  <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-8 text-center space-y-3">
                    <p className="font-semibold text-sm">{t('feed.emptyTitle')}</p>
                    <p className="text-xs text-[var(--text-muted)] leading-relaxed">
                      {t('feed.emptyDesc')}
                    </p>
                    <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
                      <button
                        type="button"
                        onClick={() => setMobileComposeOpen(true)}
                        className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--accent)] text-white px-4 py-2 text-xs font-semibold cursor-pointer"
                      >
                        <PenSquare className="w-3.5 h-3.5" />
                        {t('feed.writeFirst')}
                      </button>
                      <button
                        type="button"
                        onClick={() => setTab('peers')}
                        className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] px-4 py-2 text-xs font-semibold hover:bg-[var(--surface-muted)] cursor-pointer"
                      >
                        <Users className="w-3.5 h-3.5 text-[var(--accent)]" />
                        {t('feed.findFriends')}
                      </button>
                      {acceptedPeers.length === 0 && (
                        <button
                          type="button"
                          onClick={handleReopenOnboarding}
                          className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] px-4 py-2 text-xs font-semibold hover:bg-[var(--surface-muted)] cursor-pointer"
                        >
                          <Sparkles className="w-3.5 h-3.5 text-[var(--accent)]" />
                          {t('onboarding.showSandboxBtn')}
                        </button>
                      )}
                    </div>
                  </div>
                )
              ) : (
                <div className="space-y-4">
                  {feed.items.map((item) => (
                    <PostCard
                      key={item.post.post_id}
                      item={item}
                      ownPubkey={status.identity!.pubkey}
                      authorAvatarId={avatarMap[item.post.author_pubkey]}
                      onRefresh={refreshData}
                      showRecommendReasons={feedMode === 'recommended'}
                      onOpenAuthor={handleOpenAuthor}
                    />
                  ))}
                </div>
              )}

              {/* 純前端互動體驗沙盒（僅未加好友或手動開啟時顯示） */}
              {showSandboxDemo && (
                <SandboxDemoFeed
                  feedMode={feedMode}
                  selectedInterests={selectedInterests}
                  onCloseSandbox={() => {
                    setSandboxPreference('off');
                    setSandboxPrefState('off');
                  }}
                  onOpenPeers={() => {
                    setViewingFriendPubkey(null);
                    setTab('peers');
                  }}
                />
              )}
            </>
          )}

          {tab === 'messages' && (
            <Suspense
              fallback={
                <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-6 text-center text-xs text-[var(--text-muted)]">
                  {t('common.loading')}
                </div>
              }
            >
              <MessagesPanel
                ownPubkey={status.identity.pubkey}
                initialPeerPubkey={activeChatPeer}
                refreshNonce={refreshNonce}
                onUnreadChanged={refreshUnreadDm}
                onOpenFriendProfile={(pk) => setViewingFriendPubkey(pk)}
                onToast={showToast}
              />
            </Suspense>
          )}

          {tab === 'search' && (
            <Suspense
              fallback={
                <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-6 text-center text-xs text-[var(--text-muted)]">
                  {t('common.loading')}
                </div>
              }
            >
              <SearchPanel
                ownPubkey={status.identity.pubkey}
                peers={peers}
                avatarMap={avatarMap}
                onOpenAuthor={handleOpenAuthor}
              />
            </Suspense>
          )}

          {tab === 'peers' && (
            <Suspense
              fallback={
                <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-6 text-center text-xs text-[var(--text-muted)]">
                  {t('common.loading')}
                </div>
              }
            >
              <PeersPanel
                circles={circles}
                peers={peers}
                refreshNonce={refreshNonce}
                initialInvite={initialInvite}
                onConsumeInitialInvite={() => setInitialInvite(null)}
                onOpenFriend={(pk) => setViewingFriendPubkey(pk)}
                onOpenChat={(pk) => {
                  setViewingFriendPubkey(null);
                  setActiveChatPeer(pk);
                  setTab('messages');
                }}
                onRefresh={refreshData}
                onToast={showToast}
              />
            </Suspense>
          )}

          {tab === 'about' && (
            <Suspense
              fallback={
                <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-6 text-center text-xs text-[var(--text-muted)]">
                  {t('common.loading')}
                </div>
              }
            >
              <AboutMePanel
                identity={status.identity}
                onProfileUpdated={(id) =>
                  setStatus((prev) => (prev ? { ...prev, identity: id } : prev))
                }
                onToast={showToast}
              />
            </Suspense>
          )}

          {tab === 'settings' && (
            <Suspense
              fallback={
                <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-6 text-center text-xs text-[var(--text-muted)]">
                  {t('common.loading')}
                </div>
              }
            >
              <SettingsPanel
                identity={status.identity}
                settings={status.settings}
                recovery={status.recovery}
                appVersion={status.app_version}
                darkMode={darkMode}
                fontScale={fontScale}
                onToggleDark={() => setDarkMode((d) => !d)}
                onChangeFontScale={setFontScale}
                onSettingsUpdated={(next) =>
                  setStatus((prev) => (prev ? { ...prev, settings: next } : prev))
                }
                onRecoveryUpdated={(recovery) =>
                  setStatus((prev) => (prev ? { ...prev, recovery } : prev))
                }
                onProfileUpdated={(id) =>
                  setStatus((prev) => (prev ? { ...prev, identity: id } : prev))
                }
                onOpenAboutMe={() => {
                  setViewingFriendPubkey(null);
                  setTab('about');
                }}
                onReopenOnboarding={handleReopenOnboarding}
                onLocked={() => {
                  markManualLogout(true);
                  setViewingFriendPubkey(null);
                  setStatus((prev) => (prev ? { ...prev, unlocked: false } : prev));
                }}
                onToast={showToast}
              />
            </Suspense>
          )}
            </>
          )}
        </main>

        {/* 右側欄（桌面顯示） */}
        <aside className="hidden lg:block lg:col-span-3 space-y-4">
          <Suspense fallback={null}>
            <RulesPanel
              rules={rules}
              bypassRules={bypassRules}
              filteredOutCount={feed.filtered_out_count}
              onToggleBypass={() => setBypassRules((v) => !v)}
              onChanged={refreshData}
            />
          </Suspense>

          <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4 space-y-2 text-xs text-[var(--text-muted)] leading-relaxed">
            <h3 className="font-bold text-sm text-[var(--text)]">{t('feed.privacyTitle')}</h3>
            <p>{t('feed.privacyBody')}</p>
          </div>
        </aside>
      </div>

      {/* 手機端底部導覽列 + 浮動發文按鈕 */}
      <nav className="lg:hidden fixed bottom-0 inset-x-0 z-30 border-t border-[var(--border)] bg-[var(--surface)]/95 backdrop-blur-md pb-[env(safe-area-inset-bottom)]">
        <div className="grid grid-cols-5 h-16 items-center">
          <button
            type="button"
            onClick={() => {
              setViewingFriendPubkey(null);
              setTab('feed');
            }}
            className={`flex flex-col items-center gap-0.5 text-[11px] cursor-pointer ${
              !viewingFriendPubkey && tab === 'feed'
                ? 'text-[var(--accent)] font-bold'
                : 'text-[var(--text-muted)]'
            }`}
          >
            <Home className="w-5 h-5" />
            <span>{t('nav.feedShort')}</span>
          </button>

          <button
            type="button"
            onClick={() => {
              setViewingFriendPubkey(null);
              setTab('messages');
            }}
            className={`relative flex flex-col items-center gap-0.5 text-[11px] cursor-pointer ${
              !viewingFriendPubkey && tab === 'messages'
                ? 'text-[var(--accent)] font-bold'
                : 'text-[var(--text-muted)]'
            }`}
          >
            <div className="relative">
              <MessageSquare className="w-5 h-5" />
              {unreadDmCount > 0 && (
                <span className="absolute -top-1.5 -right-2.5 min-w-4 h-4 px-1 rounded-full bg-red-500 text-white text-[10px] font-bold flex items-center justify-center leading-none">
                  {unreadDmCount}
                </span>
              )}
            </div>
            <span>{t('nav.messages')}</span>
          </button>

          <div className="flex justify-center">
            <button
              type="button"
              onClick={() => setMobileComposeOpen(true)}
              className="w-12 h-12 -mt-4 rounded-2xl bg-[var(--accent)] text-white shadow-lg flex items-center justify-center cursor-pointer active:scale-95 transition"
              aria-label={t('nav.composeAria')}
            >
              <PenSquare className="w-5 h-5" />
            </button>
          </div>

          <button
            type="button"
            onClick={() => {
              setViewingFriendPubkey(null);
              setTab('peers');
            }}
            className={`relative flex flex-col items-center gap-0.5 text-[11px] cursor-pointer ${
              !viewingFriendPubkey && tab === 'peers'
                ? 'text-[var(--accent)] font-bold'
                : 'text-[var(--text-muted)]'
            }`}
          >
            <div className="relative">
              <Users className="w-5 h-5" />
              {incomingCount > 0 && (
                <span className="absolute -top-1.5 -right-2.5 min-w-4 h-4 px-1 rounded-full bg-red-500 text-white text-[10px] font-bold flex items-center justify-center leading-none">
                  {incomingCount}
                </span>
              )}
            </div>
            <span>{t('nav.peersShort')}</span>
          </button>

          <button
            type="button"
            onClick={() => {
              setViewingFriendPubkey(null);
              setTab('settings');
            }}
            className={`flex flex-col items-center gap-0.5 text-[11px] cursor-pointer ${
              !viewingFriendPubkey && tab === 'settings'
                ? 'text-[var(--accent)] font-bold'
                : 'text-[var(--text-muted)]'
            }`}
          >
            <Settings className="w-5 h-5" />
            <span>{t('nav.settingsShort')}</span>
          </button>
        </div>
      </nav>

      {/* 手機全螢幕發文彈窗 */}
      {mobileComposeOpen && (
        <div className="fixed inset-0 z-50 bg-black/55 flex items-end sm:items-center justify-center p-0 sm:p-4">
          <div className="w-full sm:max-w-lg rounded-t-3xl sm:rounded-3xl bg-[var(--bg)] p-4 pb-6 space-y-3">
            <div className="flex items-center justify-between">
              <h3 className="font-bold text-base">{t('nav.composeModalTitle')}</h3>
              <button
                type="button"
                onClick={() => setMobileComposeOpen(false)}
                className="p-1.5 rounded-full hover:bg-[var(--surface-muted)] cursor-pointer"
              >
                <X className="w-5 h-5" />
              </button>
            </div>
            <Composer
              compact
              initialText={composeInitialText}
              onConsumeInitialText={() => setComposeInitialText('')}
              onPublished={() => {
                setMobileComposeOpen(false);
                setTab('feed');
                refreshData();
              }}
            />
          </div>
        </div>
      )}

      {/* 輕提示 Toast */}
      {toast && (
        <div className="fixed top-16 left-1/2 -translate-x-1/2 z-50 max-w-sm w-[90%] rounded-2xl bg-[var(--text)] text-[var(--bg)] px-4 py-2.5 text-xs font-medium text-center shadow-lg">
          {toast}
        </div>
      )}
    </div>
  );
}

export default App;
