import React, { Suspense, lazy, useCallback, useEffect, useState } from 'react';
import {
  Ban,
  BellRing,
  Camera,
  Check,
  ChevronRight,
  Clock,
  Copy,
  FileText,
  MessageSquare,
  Radar,
  RefreshCw,
  Send,
  Share2,
  ShieldCheck,
  Sparkles,
  Trash2,
  UserCheck,
  UserPlus,
  Wifi,
  WifiOff,
  X,
} from 'lucide-react';
import { api, shortPubkey } from '../api';
import { useI18n } from '../i18n';
import { shareFriendCard } from '../mobileBridge';
import { buildShareInviteUrl } from '../onboarding';
import type {
  Circle,
  DiscoveredPeer,
  PeerWithStatus,
  SuggestedFriend,
  TicketPayload,
} from '../types';
import { useConfirm } from './ConfirmDialog';

const QrScannerModal = lazy(() =>
  import('./QrScannerModal').then((m) => ({ default: m.QrScannerModal })),
);
import { Avatar } from './Avatar';

interface Props {
  circles: Circle[];
  peers: PeerWithStatus[];
  refreshNonce?: number;
  initialInvite?: { ticket: string; name?: string } | null;
  onConsumeInitialInvite?: () => void;
  onOpenFriend?: (pubkey: string) => void;
  onOpenChat?: (pubkey: string) => void;
  onRefresh: () => void;
  onToast: (msg: string) => void;
}

export const PeersPanel: React.FC<Props> = ({
  circles,
  peers,
  refreshNonce = 0,
  initialInvite,
  onConsumeInitialInvite,
  onOpenFriend,
  onOpenChat,
  onRefresh,
  onToast,
}) => {
  const { t, translateCircle } = useI18n();
  const confirmDialog = useConfirm();
  const [myTicket, setMyTicket] = useState<TicketPayload | null>(null);
  const [nearby, setNearby] = useState<DiscoveredPeer[]>([]);
  const [suggestions, setSuggestions] = useState<SuggestedFriend[]>([]);
  const [scanningNearby, setScanningNearby] = useState(false);

  const [ticketInput, setTicketInput] = useState('');
  const [aliasInput, setAliasInput] = useState('');
  const [greetingInput, setGreetingInput] = useState('');
  const [selectedCircles, setSelectedCircles] = useState<string[]>(['摯友']);
  const [acceptCircleMap, setAcceptCircleMap] = useState<Record<string, string[]>>({});

  const [scannerOpen, setScannerOpen] = useState(false);
  const [busy, setBusy] = useState(false);

  const loadDiscovery = useCallback(async () => {
    setScanningNearby(true);
    try {
      const [nearbyList, sugList] = await Promise.all([
        api.discoverNearby().catch(() => [] as DiscoveredPeer[]),
        api.getFriendSuggestions().catch(() => [] as SuggestedFriend[]),
      ]);
      setNearby(nearbyList);
      setSuggestions(sugList);
    } finally {
      setScanningNearby(false);
    }
  }, []);

  useEffect(() => {
    api
      .getMyTicket()
      .then(setMyTicket)
      .catch(() => {});
    loadDiscovery();
    const timer = setInterval(loadDiscovery, 4500);
    return () => clearInterval(timer);
  }, [loadDiscovery, refreshNonce]);

  const incomingRequests = peers.filter((p) => p.peer.relationship === 'incoming_pending');
  const acceptedPeers = peers.filter((p) => p.peer.relationship === 'accepted');
  const outgoingRequests = peers.filter((p) => p.peer.relationship === 'outgoing_pending');
  const blockedPeers = peers.filter((p) => p.peer.relationship === 'blocked');

  const toggleCircleSelection = (name: string) => {
    setSelectedCircles((prev) =>
      prev.includes(name) ? prev.filter((c) => c !== name) : [...prev, name],
    );
  };

  const toggleAcceptCircle = (pubkey: string, name: string) => {
    setAcceptCircleMap((prev) => {
      const current = prev[pubkey] ?? ['摯友'];
      const next = current.includes(name)
        ? current.filter((c) => c !== name)
        : [...current, name];
      return {
        ...prev,
        [pubkey]: next.length > 0 ? next : ['預設'],
      };
    });
  };

  const deliveryToast = (status: 'delivered' | 'auto_accepted' | 'queued_offline') => {
    if (status === 'auto_accepted') return t('peers.deliveryAutoAccepted');
    if (status === 'queued_offline') return t('peers.deliveryQueued');
    return t('peers.deliveryDelivered');
  };

  const handleCopyTicket = async () => {
    if (!myTicket) return;
    await navigator.clipboard.writeText(myTicket.ticket);
    onToast(t('peers.copiedTicketToast'));
  };

  const handleShareTicket = async () => {
    if (!myTicket) return;
    const inviteLink = buildShareInviteUrl(myTicket.ticket, myTicket.display_name);
    const msg = t('peers.shareBody', { link: inviteLink, ticket: myTicket.ticket });
    const result = await shareFriendCard(t('peers.shareTitle'), msg);
    if (result === 'copied') {
      onToast(t('peers.shareCopiedToast'));
    }
  };

  const handlePasteFromClipboard = async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (!text.trim()) {
        onToast(t('peers.clipboardEmpty'));
        return;
      }
      setTicketInput(text.trim());
      onToast(t('peers.clipboardPasted'));
    } catch {
      onToast(t('peers.clipboardFailed'));
    }
  };

  const handleSendRequestFromTicket = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!ticketInput.trim()) return;
    setBusy(true);
    try {
      const res = await api.sendFriendRequest(
        ticketInput.trim(),
        aliasInput.trim(),
        selectedCircles.length > 0 ? selectedCircles : ['摯友'],
        greetingInput.trim(),
      );
      setTicketInput('');
      setAliasInput('');
      setGreetingInput('');
      onToast(deliveryToast(res.delivery_status));
      onRefresh();
      loadDiscovery();
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('peers.invalidTicketToast'));
    } finally {
      setBusy(false);
    }
  };

  const handleAddInitialInvite = async () => {
    if (!initialInvite) return;
    setBusy(true);
    try {
      const res = await api.sendFriendRequest(
        initialInvite.ticket,
        initialInvite.name || '',
        ['摯友'],
        t('peers.linkGreeting'),
      );
      onToast(deliveryToast(res.delivery_status));
      onConsumeInitialInvite?.();
      onRefresh();
      loadDiscovery();
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('peers.sendFailedToast'));
    } finally {
      setBusy(false);
    }
  };

  const handleQuickAddSuggestion = async (s: SuggestedFriend) => {
    setBusy(true);
    try {
      const res = await api.sendFriendRequest(
        s.ticket_encoded,
        s.display_name,
        ['摯友'],
        t('peers.suggestionGreeting', { names: s.mutual_friends.slice(0, 2).join(', ') }),
      );
      onToast(deliveryToast(res.delivery_status));
      onRefresh();
      loadDiscovery();
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('peers.sendFailedToast'));
    } finally {
      setBusy(false);
    }
  };

  const handleQuickAddNearby = async (d: DiscoveredPeer) => {
    setBusy(true);
    try {
      const res = await api.sendFriendRequest(
        d.ticket_encoded,
        d.display_name,
        ['摯友'],
        t('peers.nearbyGreeting'),
      );
      onToast(deliveryToast(res.delivery_status));
      onRefresh();
      loadDiscovery();
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('peers.sendFailedToast'));
    } finally {
      setBusy(false);
    }
  };

  const handleAccept = async (item: PeerWithStatus) => {
    setBusy(true);
    try {
      const chosenCircles = acceptCircleMap[item.peer.peer_pubkey] ?? ['摯友'];
      const st = await api.acceptFriendRequest(
        item.peer.peer_pubkey,
        item.peer.alias,
        chosenCircles,
      );
      onToast(
        st.status.online
          ? t('peers.acceptedOnlineToast', { name: item.peer.alias })
          : t('peers.acceptedOfflineToast', { name: item.peer.alias }),
      );
      onRefresh();
      loadDiscovery();
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('peers.acceptFailedToast'));
    } finally {
      setBusy(false);
    }
  };

  const handleSync = async (item: PeerWithStatus) => {
    setBusy(true);
    try {
      const st = await api.syncPeer(item.peer.peer_pubkey);
      onToast(
        st.online
          ? t('peers.syncedToast', { name: item.peer.alias })
          : t('peers.peerOfflineToast', { name: item.peer.alias }),
      );
      onRefresh();
      loadDiscovery();
    } catch (err) {
      onToast(
        err instanceof Error
          ? err.message
          : t('peers.peerOfflineToast', { name: item.peer.alias }),
      );
    } finally {
      setBusy(false);
    }
  };

  const handleTogglePeerCircle = async (item: PeerWithStatus, circleName: string) => {
    const cur = item.peer.circles;
    const next = cur.includes(circleName)
      ? cur.filter((c) => c !== circleName)
      : [...cur, circleName];
    await api.updatePeer(item.peer.peer_pubkey, {
      circles: next.length > 0 ? next : ['預設'],
    });
    onRefresh();
  };

  return (
    <div className="space-y-4">
      {/* 0. 透過邀請連結直接跳轉進來的一鍵確認框 */}
      {initialInvite && (
        <section className="rounded-3xl border-2 border-[var(--accent)] bg-[var(--surface)] p-5 shadow-xs space-y-3">
          <div className="flex items-start justify-between gap-2">
            <div>
              <h2 className="font-bold text-base text-[var(--accent)]">
                {t('peers.linkCardTitle')}
              </h2>
              <p className="text-xs text-[var(--text-muted)] mt-1">
                {t('peers.linkCardDesc', {
                  name: initialInvite.name || t('peers.linkCardFallbackName'),
                })}
              </p>
            </div>
            <button
              type="button"
              onClick={() => onConsumeInitialInvite?.()}
              className="p-1.5 rounded-full hover:bg-[var(--surface-muted)] cursor-pointer"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
          <div className="flex gap-2">
            <button
              type="button"
              disabled={busy}
              onClick={handleAddInitialInvite}
              className="flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white font-semibold py-2.5 text-sm cursor-pointer disabled:opacity-50"
            >
              <UserPlus className="w-4 h-4" />
              {t('peers.linkCardSubmit')}
            </button>
            <button
              type="button"
              onClick={() => onConsumeInitialInvite?.()}
              className="rounded-xl border border-[var(--border)] px-4 py-2.5 text-xs font-medium cursor-pointer"
            >
              {t('peers.skip')}
            </button>
          </div>
        </section>
      )}

      {/* 1. 收到的好友邀請 */}
      {incomingRequests.length > 0 && (
        <section className="rounded-3xl border-2 border-[var(--accent)] bg-[var(--surface)] p-5 shadow-xs space-y-3">
          <h2 className="font-bold text-base flex items-center gap-2 text-[var(--accent)]">
            <BellRing className="w-5 h-5" />
            {t('peers.incomingTitle', { count: incomingRequests.length })}
          </h2>
          <div className="space-y-3">
            {incomingRequests.map((item) => {
              const chosen = acceptCircleMap[item.peer.peer_pubkey] ?? ['摯友'];
              return (
                <div
                  key={item.peer.peer_pubkey}
                  className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-4 space-y-3"
                >
                  <div className="flex items-center gap-3 min-w-0">
                    <div className="w-10 h-10 rounded-2xl bg-[var(--accent)]/15 text-[var(--accent)] font-bold flex items-center justify-center shrink-0">
                      {item.peer.alias.slice(0, 1).toUpperCase()}
                    </div>
                    <div className="min-w-0">
                      <p className="font-bold text-sm truncate">{item.peer.alias}</p>
                      <p className="text-[11px] font-mono text-[var(--text-muted)]">
                        {shortPubkey(item.peer.peer_pubkey)}
                      </p>
                    </div>
                  </div>

                  {item.peer.request_message && (
                    <div className="rounded-xl bg-[var(--surface-muted)] px-3 py-2 text-xs">
                      “{item.peer.request_message}”
                    </div>
                  )}

                  <div>
                    <p className="text-[11px] text-[var(--text-muted)] mb-1.5">
                      {t('peers.assignCircleOnAccept')}
                    </p>
                    <div className="flex flex-wrap gap-1.5">
                      {circles.map((c) => {
                        const active = chosen.includes(c.name);
                        return (
                          <button
                            key={c.name}
                            type="button"
                            onClick={() => toggleAcceptCircle(item.peer.peer_pubkey, c.name)}
                            className={`rounded-full px-2.5 py-0.5 text-[11px] border cursor-pointer ${
                              active
                                ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                                : 'border-[var(--border)] text-[var(--text-muted)]'
                            }`}
                          >
                            {translateCircle(c.name)}
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  <div className="flex flex-wrap gap-2">
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => handleAccept(item)}
                      className="flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl bg-[var(--verified)] text-white font-semibold py-2 px-3 text-xs cursor-pointer hover:opacity-90 disabled:opacity-50"
                    >
                      <Check className="w-4 h-4" />
                      {t('peers.acceptBtn')}
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={async () => {
                        await api.rejectFriendRequest(item.peer.peer_pubkey);
                        onToast(t('peers.rejectedToast', { name: item.peer.alias }));
                        onRefresh();
                        loadDiscovery();
                      }}
                      className="inline-flex items-center justify-center gap-1 rounded-xl border border-[var(--border)] px-3 py-2 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
                    >
                      <X className="w-3.5 h-3.5" />
                      {t('peers.skip')}
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={async () => {
                        await api.blockPeer(item.peer.peer_pubkey);
                        onToast(t('peers.blockedToast', { name: item.peer.alias }));
                        onRefresh();
                        loadDiscovery();
                      }}
                      className="inline-flex items-center justify-center gap-1 rounded-xl border border-[var(--border)] px-3 py-2 text-xs text-red-600 hover:bg-red-500/10 cursor-pointer"
                    >
                      <Ban className="w-3.5 h-3.5" />
                      {t('peers.blockBtn')}
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        </section>
      )}

      {/* 2. 跨網路共同好友推薦：你可能認識的人 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5">
        <div className="flex items-center justify-between gap-2 mb-1">
          <h2 className="font-bold text-base flex items-center gap-2">
            <Sparkles className="w-5 h-5 text-[var(--accent)]" />
            {t('peers.suggestionsTitle')}
          </h2>
          <button
            type="button"
            onClick={loadDiscovery}
            disabled={scanningNearby}
            className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] px-2.5 py-1 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${scanningNearby ? 'animate-spin' : ''}`} />
            {t('peers.refreshSuggestions')}
          </button>
        </div>
        <p className="text-xs text-[var(--text-muted)] mb-3">
          {t('peers.suggestionsDesc')}
        </p>

        {suggestions.length === 0 ? (
          <div className="rounded-2xl bg-[var(--bg)] p-4 text-xs text-[var(--text-muted)] text-center leading-relaxed">
            {t('peers.suggestionsEmpty')}
          </div>
        ) : (
          <div className="space-y-2.5">
            {suggestions.map((s) => (
              <div
                key={s.pubkey}
                className="flex items-center justify-between gap-3 rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-3.5"
              >
                <div className="flex items-center gap-3 min-w-0">
                  <div className="w-10 h-10 rounded-2xl bg-[var(--accent)]/15 text-[var(--accent)] font-bold flex items-center justify-center shrink-0">
                    {s.display_name.slice(0, 1).toUpperCase()}
                  </div>
                  <div className="min-w-0">
                    <p className="font-bold text-sm truncate">{s.display_name}</p>
                    <p className="text-[11px] text-[var(--accent)] truncate">
                      {t('peers.mutualFriends', {
                        count: s.mutual_count,
                        names: s.mutual_friends.slice(0, 3).join(', '),
                      })}
                    </p>
                  </div>
                </div>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => handleQuickAddSuggestion(s)}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-3.5 py-2 text-xs font-semibold cursor-pointer shrink-0 disabled:opacity-50"
                >
                  <UserPlus className="w-3.5 h-3.5" />
                  {t('peers.quickAddBtn')}
                </button>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* 3. 用連結、邀請碼或 QR Code 加好友 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5">
        <div className="flex flex-wrap items-center justify-between gap-2 mb-3">
          <h2 className="font-bold text-base flex items-center gap-2">
            <UserPlus className="w-5 h-5 text-[var(--accent)]" />
            {t('peers.addByCodeTitle')}
          </h2>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={handlePasteFromClipboard}
              className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
            >
              <Copy className="w-3.5 h-3.5 text-[var(--accent)]" />
              {t('peers.pasteClipboard')}
            </button>
            <button
              type="button"
              onClick={() => setScannerOpen(true)}
              className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
            >
              <Camera className="w-3.5 h-3.5 text-[var(--accent)]" />
              {t('peers.scanQr')}
            </button>
          </div>
        </div>

        <form onSubmit={handleSendRequestFromTicket} className="space-y-3">
          <input
            type="text"
            value={ticketInput}
            onChange={(e) => setTicketInput(e.target.value)}
            placeholder={t('peers.ticketPlaceholder')}
            className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-xs sm:text-sm outline-none focus:border-[var(--accent)]"
          />
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <input
              type="text"
              value={aliasInput}
              onChange={(e) => setAliasInput(e.target.value)}
              placeholder={t('peers.aliasPlaceholder')}
              className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-xs sm:text-sm outline-none focus:border-[var(--accent)]"
            />
            <input
              type="text"
              value={greetingInput}
              onChange={(e) => setGreetingInput(e.target.value)}
              placeholder={t('peers.greetingPlaceholder')}
              className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-xs sm:text-sm outline-none focus:border-[var(--accent)]"
            />
          </div>
          <div>
            <p className="text-xs text-[var(--text-muted)] mb-1.5">{t('peers.circlesLabel')}</p>
            <div className="flex flex-wrap gap-1.5">
              {circles.map((c) => {
                const active = selectedCircles.includes(c.name);
                return (
                  <button
                    key={c.name}
                    type="button"
                    onClick={() => toggleCircleSelection(c.name)}
                    className={`rounded-full px-3 py-1 text-xs font-medium border cursor-pointer transition ${
                      active
                        ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                        : 'border-[var(--border)] bg-[var(--bg)] text-[var(--text-muted)]'
                    }`}
                  >
                    {translateCircle(c.name)}
                  </button>
                );
              })}
            </div>
          </div>
          <button
            type="submit"
            disabled={busy || !ticketInput.trim()}
            className="w-full rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white font-semibold py-2.5 text-sm disabled:opacity-50 cursor-pointer"
          >
            {t('peers.sendRequestBtn')}
          </button>
        </form>
      </section>

      {/* 4. 我的專屬邀請名片與一鍵分享 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5">
        <h2 className="font-bold text-base mb-1 flex items-center gap-2">
          <ShieldCheck className="w-5 h-5 text-[var(--verified)]" />
          {t('peers.myCardTitle')}
        </h2>
        <p className="text-xs text-[var(--text-muted)] mb-4">
          {t('peers.myCardDesc')}
        </p>

        {myTicket ? (
          <div className="flex flex-col sm:flex-row items-center gap-4">
            <div
              className="w-40 h-40 rounded-2xl bg-white p-2 border border-[var(--border)] shrink-0 [&>svg]:w-full [&>svg]:h-full"
              dangerouslySetInnerHTML={{ __html: myTicket.qr_svg }}
            />
            <div className="w-full min-w-0 space-y-2.5">
              <div className="rounded-xl bg-[var(--surface-muted)] p-2.5 text-[11px] font-mono break-all max-h-20 overflow-y-auto">
                {myTicket.ticket}
              </div>
              <div className="flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={handleShareTicket}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-4 py-2 text-xs font-semibold cursor-pointer"
                >
                  <Share2 className="w-3.5 h-3.5" />
                  {t('peers.shareInviteBtn')}
                </button>
                <button
                  type="button"
                  onClick={handleCopyTicket}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] hover:bg-[var(--surface-muted)] px-4 py-2 text-xs font-semibold cursor-pointer"
                >
                  <Copy className="w-3.5 h-3.5 text-[var(--accent)]" />
                  {t('peers.copyInviteBtn')}
                </button>
              </div>
            </div>
          </div>
        ) : (
          <p className="text-xs text-[var(--text-muted)]">{t('peers.generatingCard')}</p>
        )}
      </section>

      {/* 5. 我的好友名單 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5">
        <h2 className="font-bold text-base mb-3">
          {t('peers.friendsListTitle', { count: acceptedPeers.length })}
        </h2>
        {acceptedPeers.length === 0 ? (
          <div className="space-y-3 py-2">
            <p className="text-sm text-[var(--text-muted)] py-2 text-center">
              {t('peers.friendsEmpty')}
            </p>
            <div className="rounded-2xl border border-dashed border-[var(--border)] bg-[var(--bg)] p-3.5 text-xs text-[var(--text-muted)] space-y-1">
              <p className="font-semibold text-[var(--text)]">{t('peers.soloTestTitle')}</p>
              <p className="leading-relaxed">{t('peers.soloTestDesc')}</p>
            </div>
          </div>
        ) : (
          <div className="space-y-3">
            {acceptedPeers.map((item) => {
              const { peer, status } = item;
              return (
                <div
                  key={peer.peer_pubkey}
                  onClick={() => onOpenFriend?.(peer.peer_pubkey)}
                  role="button"
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      onOpenFriend?.(peer.peer_pubkey);
                    }
                  }}
                  className="rounded-2xl border border-[var(--border)] hover:border-[var(--accent)]/60 bg-[var(--bg)] p-3.5 space-y-2.5 cursor-pointer transition"
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="flex items-start gap-2.5 min-w-0 flex-1">
                      <Avatar
                        name={peer.alias}
                        avatarMediaId={peer.profile?.avatar_media_id}
                        sizeClass="w-10 h-10"
                      />
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-bold text-sm truncate flex items-center gap-1">
                            {peer.alias}
                            <ChevronRight className="w-3.5 h-3.5 text-[var(--text-muted)]" />
                          </span>
                          {status.online ? (
                            <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2 py-0.5 text-[11px] font-medium text-emerald-700 dark:text-emerald-300">
                              <Wifi className="w-3 h-3" />
                              {t('common.online')}
                            </span>
                          ) : (
                            <span className="inline-flex items-center gap-1 rounded-full bg-[var(--surface-muted)] px-2 py-0.5 text-[11px] text-[var(--text-muted)]">
                              <WifiOff className="w-3 h-3" />
                              {t('peers.offlineSyncHint')}
                            </span>
                          )}
                        </div>
                        {peer.profile?.bio?.visible && peer.profile.bio.value && (
                          <p className="text-xs text-[var(--text-muted)] mt-1 truncate">
                            {peer.profile.bio.value}
                          </p>
                        )}
                      </div>
                    </div>

                    <div
                      className="flex items-center gap-1 shrink-0"
                      onClick={(e) => e.stopPropagation()}
                    >
                      {onOpenChat && (
                        <button
                          type="button"
                          onClick={() => onOpenChat(peer.peer_pubkey)}
                          className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] px-2 py-1.5 text-[11px] font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
                          title={t('peers.dmTitle')}
                        >
                          <MessageSquare className="w-3.5 h-3.5 text-[var(--accent)]" />
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={() => onOpenFriend?.(peer.peer_pubkey)}
                        className="inline-flex items-center gap-1 rounded-xl bg-[var(--accent)]/12 text-[var(--accent)] px-2.5 py-1.5 text-[11px] font-semibold hover:bg-[var(--accent)]/20 cursor-pointer"
                        title={t('peers.viewPostsTitle')}
                      >
                        <FileText className="w-3.5 h-3.5" />
                        <span>{t('peers.viewPostsBtn')}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => handleSync(item)}
                        disabled={busy}
                        title={t('peers.syncTitle')}
                        className="p-2 rounded-xl border border-[var(--border)] hover:bg-[var(--surface-muted)] cursor-pointer disabled:opacity-40"
                      >
                        <RefreshCw className="w-3.5 h-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={async () => {
                          await api.blockPeer(peer.peer_pubkey);
                          onToast(t('peers.blockedToast', { name: peer.alias }));
                          onRefresh();
                          loadDiscovery();
                        }}
                        title={t('peers.blockTitle')}
                        className="p-2 rounded-xl border border-[var(--border)] hover:bg-[var(--surface-muted)] cursor-pointer"
                      >
                        <Ban className="w-3.5 h-3.5 text-amber-600" />
                      </button>
                      <button
                        type="button"
                        onClick={async () => {
                          const ok = await confirmDialog({
                            title: t('peers.removeModalTitle'),
                            message: t('peers.removeConfirm', { name: peer.alias }),
                            confirmLabel: t('peers.removeTitle'),
                            tone: 'danger',
                          });
                          if (ok) {
                            await api.deletePeer(peer.peer_pubkey);
                            onRefresh();
                            loadDiscovery();
                          }
                        }}
                        title={t('peers.removeTitle')}
                        className="p-2 rounded-xl border border-[var(--border)] hover:bg-red-500/10 text-red-600 cursor-pointer"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>

                  <div
                    className="flex flex-wrap gap-1.5"
                    onClick={(e) => e.stopPropagation()}
                  >
                    {circles.map((c) => {
                      const inCircle = peer.circles.includes(c.name);
                      return (
                        <button
                          key={c.name}
                          type="button"
                          onClick={() => handleTogglePeerCircle(item, c.name)}
                          className={`rounded-full px-2.5 py-0.5 text-[11px] border cursor-pointer transition ${
                            inCircle
                              ? 'border-[var(--accent)] bg-[var(--accent)]/12 text-[var(--accent)] font-medium'
                              : 'border-[var(--border)] text-[var(--text-muted)]'
                          }`}
                        >
                          {translateCircle(c.name)}
                        </button>
                      );
                    })}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* 6. 已送出等待確認中的邀請 */}
      {outgoingRequests.length > 0 && (
        <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-3">
          <h2 className="font-bold text-base flex items-center gap-2">
            <Clock className="w-4 h-4 text-amber-600" />
            {t('peers.outgoingTitle', { count: outgoingRequests.length })}
          </h2>
          <div className="space-y-2.5">
            {outgoingRequests.map((item) => (
              <div
                key={item.peer.peer_pubkey}
                className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-3.5"
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="font-bold text-sm truncate">{item.peer.alias}</span>
                    <span className="rounded-full bg-amber-500/12 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:text-amber-300">
                      {t('peers.waitingAccept')}
                    </span>
                  </div>
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={async () => {
                      setBusy(true);
                      try {
                        const res = await api.resendFriendRequest(item.peer.peer_pubkey);
                        onToast(deliveryToast(res.delivery_status));
                        onRefresh();
                      } finally {
                        setBusy(false);
                      }
                    }}
                    className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
                  >
                    <Send className="w-3 h-3" />
                    {t('peers.resendBtn')}
                  </button>
                  <button
                    type="button"
                    onClick={async () => {
                      await api.rejectFriendRequest(item.peer.peer_pubkey);
                      onToast(t('peers.cancelledToast', { name: item.peer.alias }));
                      onRefresh();
                      loadDiscovery();
                    }}
                    className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs text-red-600 hover:bg-red-500/10 cursor-pointer"
                  >
                    {t('peers.cancelRequestBtn')}
                  </button>
                </div>
              </div>
            ))}
          </div>
        </section>
      )}

      {/* 7. 面對面／同一 Wi-Fi 快捷（選用） */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5">
        <div className="flex items-center justify-between gap-2 mb-1">
          <h2 className="font-bold text-base flex items-center gap-2">
            <Radar className="w-5 h-5 text-[var(--accent)]" />
            {t('peers.nearbyTitle')}
          </h2>
          <button
            type="button"
            onClick={loadDiscovery}
            disabled={scanningNearby}
            className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] px-2.5 py-1 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${scanningNearby ? 'animate-spin' : ''}`} />
            {t('peers.nearbyScan')}
          </button>
        </div>
        <p className="text-xs text-[var(--text-muted)] mb-3">
          {t('peers.nearbyDesc')}
        </p>

        {nearby.length === 0 ? (
          <div className="rounded-2xl bg-[var(--bg)] p-4 text-xs text-[var(--text-muted)] text-center">
            {t('peers.nearbyEmpty')}
          </div>
        ) : (
          <div className="space-y-2.5">
            {nearby.map((d) => (
              <div
                key={d.pubkey}
                className="flex items-center justify-between gap-3 rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-3.5"
              >
                <div className="flex items-center gap-3 min-w-0">
                  <div className="w-10 h-10 rounded-2xl bg-[var(--accent)]/15 text-[var(--accent)] font-bold flex items-center justify-center shrink-0">
                    {d.display_name.slice(0, 1).toUpperCase()}
                  </div>
                  <div className="min-w-0">
                    <p className="font-bold text-sm truncate">{d.display_name}</p>
                    <p className="text-[11px] text-[var(--text-muted)] truncate">
                      {d.bio || t('peers.nearbyBioFallback')}
                    </p>
                  </div>
                </div>

                {d.relationship === 'accepted' ? (
                  <span className="inline-flex items-center gap-1 rounded-xl bg-emerald-500/12 px-3 py-1.5 text-xs font-medium text-emerald-700 dark:text-emerald-300 shrink-0">
                    <UserCheck className="w-3.5 h-3.5" />
                    {t('peers.alreadyFriend')}
                  </span>
                ) : d.relationship === 'outgoing_pending' ? (
                  <span className="inline-flex items-center gap-1 rounded-xl bg-amber-500/12 px-3 py-1.5 text-xs font-medium text-amber-700 dark:text-amber-300 shrink-0">
                    <Clock className="w-3.5 h-3.5" />
                    {t('peers.pendingBadge')}
                  </span>
                ) : d.relationship === 'incoming_pending' ? (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => {
                      const item = peers.find((p) => p.peer.peer_pubkey === d.pubkey);
                      if (item) handleAccept(item);
                    }}
                    className="inline-flex items-center gap-1 rounded-xl bg-[var(--verified)] text-white px-3 py-1.5 text-xs font-semibold cursor-pointer shrink-0"
                  >
                    <Check className="w-3.5 h-3.5" />
                    {t('peers.acceptShort')}
                  </button>
                ) : d.relationship === 'blocked' ? (
                  <span className="text-xs text-red-500 shrink-0">{t('peers.blockedBadge')}</span>
                ) : (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => handleQuickAddNearby(d)}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-3.5 py-2 text-xs font-semibold cursor-pointer shrink-0"
                  >
                    <UserPlus className="w-3.5 h-3.5" />
                    {t('peers.addFriendBtn')}
                  </button>
                )}
              </div>
            ))}
          </div>
        )}
      </section>

      {/* 已封鎖名單 */}
      {blockedPeers.length > 0 && (
        <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4">
          <h3 className="font-bold text-xs text-[var(--text-muted)] mb-2">
            {t('peers.blockedListTitle', { count: blockedPeers.length })}
          </h3>
          <div className="space-y-2">
            {blockedPeers.map((item) => (
              <div
                key={item.peer.peer_pubkey}
                className="flex items-center justify-between text-xs rounded-xl bg-[var(--bg)] px-3 py-2"
              >
                <span className="truncate">{item.peer.alias}</span>
                <button
                  type="button"
                  onClick={async () => {
                    await api.deletePeer(item.peer.peer_pubkey);
                    onToast(t('peers.unblockedToast', { name: item.peer.alias }));
                    onRefresh();
                    loadDiscovery();
                  }}
                  className="text-[var(--accent)] font-medium hover:underline cursor-pointer"
                >
                  {t('peers.unblockBtn')}
                </button>
              </div>
            ))}
          </div>
        </section>
      )}

      <Suspense fallback={null}>
        <QrScannerModal
          open={scannerOpen}
          onClose={() => setScannerOpen(false)}
          onDecoded={(code) => {
            setTicketInput(code);
            onToast(t('peers.scannedToast'));
          }}
        />
      </Suspense>
    </div>
  );
};
