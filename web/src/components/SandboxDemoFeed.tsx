import React, { useState } from 'react';
import {
  Clock,
  Globe,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Wifi,
  WifiOff,
  X,
} from 'lucide-react';
import { useI18n } from '../i18n';

interface Props {
  feedMode: 'recommended' | 'chronological';
  selectedInterests: string[];
  onCloseSandbox: () => void;
  onOpenPeers: () => void;
}

const DEMO_EMOJIS = ['👍', '❤️', '✨'] as const;

export const SandboxDemoFeed: React.FC<Props> = ({
  feedMode,
  selectedInterests,
  onCloseSandbox,
  onOpenPeers,
}) => {
  const { t } = useI18n();
  const [peerSimulatedOffline, setPeerSimulatedOffline] = useState(false);
  const [showSigGuide, setShowSigGuide] = useState(false);
  const [myReactions, setMyReactions] = useState<Record<string, string | null>>({});

  const toggleReaction = (demoId: string, emoji: string) => {
    setMyReactions((prev) => ({
      ...prev,
      [demoId]: prev[demoId] === emoji ? null : emoji,
    }));
  };

  const matchedTopic = selectedInterests[0];

  return (
    <section data-testid="sandbox-demo-feed" className="space-y-3">
      {/* 體驗沙盒橫幅：明確告知僅本機預覽，絕不寫入資料庫 */}
      <div className="rounded-2xl border border-amber-400/50 bg-amber-500/10 px-4 py-3 flex flex-wrap items-center justify-between gap-2">
        <div className="space-y-0.5 min-w-0">
          <div className="flex items-center gap-1.5 text-xs font-bold text-amber-800 dark:text-amber-300">
            <Sparkles className="w-3.5 h-3.5 shrink-0" />
            <span>{t('sandbox.bannerTitle')}</span>
          </div>
          <p className="text-[11px] text-[var(--text-muted)] leading-relaxed">
            {t('sandbox.bannerDesc')}
          </p>
        </div>
        <button
          type="button"
          onClick={onCloseSandbox}
          className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] bg-[var(--surface)] hover:bg-[var(--surface-muted)] px-3 py-1.5 text-xs font-semibold cursor-pointer shrink-0"
        >
          <X className="w-3.5 h-3.5" />
          <span>{t('sandbox.closeBtn')}</span>
        </button>
      </div>

      {/* 範例貼文 1：在場導覽小幫手（Ed25519 本機防竄改示範） */}
      <article className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4 sm:p-5 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2.5">
            <div className="w-9 h-9 rounded-2xl bg-[var(--accent)] text-white font-bold text-sm flex items-center justify-center shrink-0">
              H
            </div>
            <div>
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="font-bold text-sm">{t('sandbox.post1Author')}</span>
                <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/12 text-amber-700 dark:text-amber-300 px-2 py-0.5 text-[10px] font-semibold">
                  {t('sandbox.demoBadge')}
                </span>
              </div>
              <p className="text-[11px] text-[var(--text-muted)]">{t('sandbox.post1Meta')}</p>
            </div>
          </div>

          <button
            type="button"
            onClick={() => setShowSigGuide((v) => !v)}
            className="inline-flex items-center gap-1 rounded-full bg-emerald-500/12 text-[var(--verified)] px-2.5 py-1 text-[11px] font-semibold cursor-pointer"
          >
            <ShieldCheck className="w-3.5 h-3.5" />
            <span>{t('post.verified')}</span>
          </button>
        </div>

        <p className="text-sm leading-relaxed whitespace-pre-wrap">{t('sandbox.post1Body')}</p>

        {showSigGuide && (
          <div className="rounded-2xl bg-[var(--surface-muted)] p-3 text-[11px] font-mono text-[var(--text-muted)] space-y-1">
            <p>{t('sandbox.post1ProofLine1')}</p>
            <p>{t('sandbox.post1ProofLine2')}</p>
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <div className="flex items-center gap-1.5">
            {DEMO_EMOJIS.map((emoji) => {
              const active = myReactions.post1 === emoji;
              return (
                <button
                  key={emoji}
                  type="button"
                  onClick={() => toggleReaction('post1', emoji)}
                  className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs cursor-pointer transition ${
                    active
                      ? 'border-[var(--accent)] bg-[var(--accent)]/12 font-bold'
                      : 'border-[var(--border)] hover:bg-[var(--surface-muted)]'
                  }`}
                >
                  <span>{emoji}</span>
                  <span>{active ? 2 : 1}</span>
                </button>
              );
            })}
          </div>
          <button
            type="button"
            onClick={onOpenPeers}
            className="text-xs font-semibold text-[var(--accent)] hover:underline cursor-pointer"
          >
            {t('sandbox.inviteShortcut')}
          </button>
        </div>
      </article>

      {/* 範例貼文 2：模擬好友在場／離線即時抹除互動示範 */}
      <article className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4 sm:p-5 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2.5">
            <div
              className={`w-9 h-9 rounded-2xl font-bold text-sm flex items-center justify-center shrink-0 ${
                peerSimulatedOffline
                  ? 'bg-[var(--surface-muted)] text-[var(--text-muted)]'
                  : 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-300'
              }`}
            >
              {t('sandbox.post2Avatar')}
            </div>
            <div>
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="font-bold text-sm">{t('sandbox.post2Author')}</span>
                <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/12 text-amber-700 dark:text-amber-300 px-2 py-0.5 text-[10px] font-semibold">
                  {t('sandbox.demoBadge')}
                </span>
                <span
                  className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                    peerSimulatedOffline
                      ? 'bg-[var(--surface-muted)] text-[var(--text-muted)]'
                      : 'bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                  }`}
                >
                  {peerSimulatedOffline ? (
                    <>
                      <WifiOff className="w-3 h-3" />
                      <span>{t('common.offline')}</span>
                    </>
                  ) : (
                    <>
                      <Wifi className="w-3 h-3" />
                      <span>{t('post.sourceOnline')}</span>
                    </>
                  )}
                </span>
              </div>
              <p className="text-[11px] text-[var(--text-muted)]">{t('sandbox.post2Meta')}</p>
            </div>
          </div>

          <button
            type="button"
            data-testid="sandbox-toggle-offline"
            onClick={() => setPeerSimulatedOffline((v) => !v)}
            className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--accent)]/50 bg-[var(--accent)]/10 text-[var(--accent)] hover:bg-[var(--accent)]/20 px-3 py-1.5 text-xs font-semibold cursor-pointer transition"
          >
            {peerSimulatedOffline ? (
              <>
                <RefreshCw className="w-3.5 h-3.5" />
                <span>{t('sandbox.simulateOnlineBtn')}</span>
              </>
            ) : (
              <>
                <WifiOff className="w-3.5 h-3.5" />
                <span>{t('sandbox.simulateOfflineBtn')}</span>
              </>
            )}
          </button>
        </div>

        {peerSimulatedOffline ? (
          <div className="rounded-2xl border border-dashed border-[var(--border)] bg-[var(--bg)] p-4 text-center space-y-1.5">
            <p className="text-xs font-bold text-[var(--text)]">
              {t('sandbox.ephemeralClearedTitle')}
            </p>
            <p className="text-[11px] text-[var(--text-muted)] leading-relaxed">
              {t('sandbox.ephemeralClearedDesc')}
            </p>
          </div>
        ) : (
          <>
            <p className="text-sm leading-relaxed">{t('sandbox.post2Body')}</p>
            {/* 內嵌純向量夕陽風景圖卡（零外部請求） */}
            <div className="overflow-hidden rounded-2xl border border-[var(--border)]">
              <svg
                viewBox="0 0 640 240"
                className="w-full h-36 sm:h-44 block"
                role="img"
                aria-label={t('sandbox.post2ImageAlt')}
              >
                <defs>
                  <linearGradient id="hereonDemoSky" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" stopColor="#F4B07A" />
                    <stop offset="55%" stopColor="#E47A3C" />
                    <stop offset="100%" stopColor="#B84B27" />
                  </linearGradient>
                </defs>
                <rect width="640" height="240" fill="url(#hereonDemoSky)" />
                <circle cx="470" cy="96" r="42" fill="#FFF2D6" opacity="0.92" />
                <path
                  d="M0 170 Q130 120 260 164 T520 148 L640 162 L640 240 L0 240 Z"
                  fill="#6E3522"
                  opacity="0.72"
                />
                <path
                  d="M0 198 Q180 156 360 194 T640 182 L640 240 L0 240 Z"
                  fill="#3A1E15"
                  opacity="0.9"
                />
              </svg>
            </div>
            <div className="flex items-center gap-1.5 pt-1">
              {DEMO_EMOJIS.map((emoji) => {
                const active = myReactions.post2 === emoji;
                return (
                  <button
                    key={emoji}
                    type="button"
                    onClick={() => toggleReaction('post2', emoji)}
                    className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs cursor-pointer transition ${
                      active
                        ? 'border-[var(--accent)] bg-[var(--accent)]/12 font-bold'
                        : 'border-[var(--border)] hover:bg-[var(--surface-muted)]'
                    }`}
                  >
                    <span>{emoji}</span>
                    <span>{active ? 4 : 3}</span>
                  </button>
                );
              })}
            </div>
          </>
        )}
      </article>

      {/* 範例貼文 3：朋友的朋友公開探索 + 白箱推薦理由即時聯動 */}
      <article className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4 sm:p-5 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2.5">
            <div className="w-9 h-9 rounded-2xl bg-sky-500/15 text-sky-700 dark:text-sky-300 font-bold text-sm flex items-center justify-center shrink-0">
              {t('sandbox.post3Avatar')}
            </div>
            <div>
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="font-bold text-sm">{t('sandbox.post3Author')}</span>
                <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/12 text-amber-700 dark:text-amber-300 px-2 py-0.5 text-[10px] font-semibold">
                  {t('sandbox.demoBadge')}
                </span>
                <span className="inline-flex items-center gap-1 rounded-full bg-sky-500/12 text-sky-700 dark:text-sky-300 px-2 py-0.5 text-[10px] font-semibold">
                  <Globe className="w-3 h-3" />
                  <span>{t('post.publicDiscoveryBadge')}</span>
                </span>
              </div>
              <p className="text-[11px] text-[var(--text-muted)]">{t('sandbox.post3Meta')}</p>
            </div>
          </div>

          <span className="inline-flex items-center gap-1 rounded-full bg-[var(--surface-muted)] px-2.5 py-1 text-[10px] font-medium text-[var(--text-muted)]">
            {feedMode === 'recommended' ? (
              <>
                <Sparkles className="w-3 h-3 text-[var(--accent)]" />
                <span>{t('feed.modeRecommended')}</span>
              </>
            ) : (
              <>
                <Clock className="w-3 h-3 text-[var(--accent)]" />
                <span>{t('feed.modeChronological')}</span>
              </>
            )}
          </span>
        </div>

        {/* 白箱推薦理由透明標籤（僅於推薦模式顯示，並即時反映已點選興趣） */}
        {feedMode === 'recommended' && (
          <div className="flex flex-wrap items-center gap-1.5">
            {matchedTopic && (
              <span className="inline-flex items-center gap-1 rounded-full bg-[var(--accent)]/12 text-[var(--accent)] px-2.5 py-0.5 text-[11px] font-semibold">
                {t('reason.manualInterest', { kw: matchedTopic })}
              </span>
            )}
            <span className="inline-flex items-center gap-1 rounded-full bg-[var(--surface-muted)] text-[var(--text-muted)] px-2.5 py-0.5 text-[11px]">
              {t('reason.publicDiscovery')}
            </span>
          </div>
        )}

        <p className="text-sm leading-relaxed">{t('sandbox.post3Body')}</p>

        <div className="flex items-center gap-1.5 pt-1">
          {DEMO_EMOJIS.map((emoji) => {
            const active = myReactions.post3 === emoji;
            return (
              <button
                key={emoji}
                type="button"
                onClick={() => toggleReaction('post3', emoji)}
                className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs cursor-pointer transition ${
                  active
                    ? 'border-[var(--accent)] bg-[var(--accent)]/12 font-bold'
                    : 'border-[var(--border)] hover:bg-[var(--surface-muted)]'
                }`}
              >
                <span>{emoji}</span>
                <span>{active ? 6 : 5}</span>
              </button>
            );
          })}
        </div>
      </article>
    </section>
  );
};
