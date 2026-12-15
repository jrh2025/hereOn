import React, { useState } from 'react';
import {
  CheckCircle2,
  Circle,
  Eye,
  EyeOff,
  PenSquare,
  Share2,
  Sparkles,
  User,
  Users,
  X,
} from 'lucide-react';
import { api } from '../api';
import { useI18n } from '../i18n';
import { shareFriendCard } from '../mobileBridge';
import { buildShareInviteUrl } from '../onboarding';

interface Props {
  hasOwnPost: boolean;
  hasProfileUpdated: boolean;
  acceptedPeerCount: number;
  selectedInterests: string[];
  sandboxVisible: boolean;
  onUseTemplate: (text: string) => void;
  onInterestAdded: (keyword: string) => void;
  onOpenAbout: () => void;
  onOpenPeers: () => void;
  onToggleSandbox: () => void;
  onDismiss: () => void;
  onToast: (msg: string) => void;
}

export const OnboardingHub: React.FC<Props> = ({
  hasOwnPost,
  hasProfileUpdated,
  acceptedPeerCount,
  selectedInterests,
  sandboxVisible,
  onUseTemplate,
  onInterestAdded,
  onOpenAbout,
  onOpenPeers,
  onToggleSandbox,
  onDismiss,
  onToast,
}) => {
  const { t } = useI18n();
  const [busyTopic, setBusyTopic] = useState<string | null>(null);
  const [sharingInvite, setSharingInvite] = useState(false);

  const hasInterests = selectedInterests.length > 0;
  const completedCount = [
    hasOwnPost,
    hasInterests,
    hasProfileUpdated,
    acceptedPeerCount > 0,
  ].filter(Boolean).length;

  const templates = [
    { label: t('onboarding.tpl1Label'), text: t('onboarding.tpl1Text') },
    { label: t('onboarding.tpl2Label'), text: t('onboarding.tpl2Text') },
    { label: t('onboarding.tpl3Label'), text: t('onboarding.tpl3Text') },
  ];

  const quickTopics = t('onboarding.quickTopics')
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean)
    .slice(0, 6);

  const handlePickTopic = async (kw: string) => {
    if (busyTopic) return;
    setBusyTopic(kw);
    try {
      await api.addRecommendInterest(kw);
      onInterestAdded(kw);
      onToast(t('onboarding.topicAddedToast', { kw }));
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('common.unknownError'));
    } finally {
      setBusyTopic(null);
    }
  };

  const handleQuickShareInvite = async () => {
    if (sharingInvite) return;
    setSharingInvite(true);
    try {
      const ticket = await api.getMyTicket();
      const inviteLink = buildShareInviteUrl(ticket.ticket, ticket.display_name);
      const msg = t('peers.shareBody', { link: inviteLink, ticket: ticket.ticket });
      const res = await shareFriendCard(t('peers.shareTitle'), msg);
      if (res === 'copied') {
        onToast(t('peers.shareCopiedToast'));
      }
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('common.unknownError'));
    } finally {
      setSharingInvite(false);
    }
  };

  return (
    <section
      data-testid="onboarding-hub"
      className="rounded-3xl border border-[var(--accent)]/35 bg-[var(--surface)] p-4 sm:p-5 space-y-4 shadow-2xs"
    >
      <div className="flex items-start justify-between gap-3">
        <div className="space-y-1">
          <div className="inline-flex items-center gap-1.5 rounded-full bg-[var(--accent)]/12 text-[var(--accent)] px-2.5 py-0.5 text-[11px] font-bold">
            <Sparkles className="w-3.5 h-3.5" />
            <span>{t('onboarding.badge', { done: completedCount, total: 4 })}</span>
          </div>
          <h2 className="font-bold text-base sm:text-lg leading-snug">
            {t('onboarding.title')}
          </h2>
          <p className="text-xs text-[var(--text-muted)] leading-relaxed">
            {t('onboarding.subtitle')}
          </p>
        </div>
        <button
          type="button"
          onClick={onDismiss}
          title={t('onboarding.dismissBtn')}
          aria-label={t('onboarding.dismissBtn')}
          className="p-1.5 rounded-full text-[var(--text-muted)] hover:bg-[var(--surface-muted)] cursor-pointer shrink-0"
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      {/* 四步即時互動任務清單 */}
      <div className="space-y-2.5">
        {/* 步驟 1：寫下第一篇本機簽章筆記 + 破冰範本 */}
        <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-3.5 space-y-2.5">
          <div className="flex items-start gap-2.5">
            {hasOwnPost ? (
              <CheckCircle2 className="w-4 h-4 text-[var(--verified)] mt-0.5 shrink-0" />
            ) : (
              <Circle className="w-4 h-4 text-[var(--accent)] mt-0.5 shrink-0" />
            )}
            <div className="flex-1 min-w-0">
              <p className="text-xs sm:text-sm font-semibold">{t('onboarding.step1Title')}</p>
              <p className="text-[11px] text-[var(--text-muted)] mt-0.5">
                {t('onboarding.step1Desc')}
              </p>
            </div>
          </div>
          <div className="flex flex-wrap gap-1.5 pl-6">
            {templates.map((tpl) => (
              <button
                key={tpl.label}
                type="button"
                onClick={() => onUseTemplate(tpl.text)}
                className="inline-flex items-center gap-1 rounded-full border border-[var(--border)] bg-[var(--surface)] hover:border-[var(--accent)] px-2.5 py-1 text-[11px] font-medium cursor-pointer transition"
              >
                <PenSquare className="w-3 h-3 text-[var(--accent)]" />
                <span>{tpl.label}</span>
              </button>
            ))}
          </div>
        </div>

        {/* 步驟 2：挑選興趣主題（即時聯動本機白箱推薦） */}
        <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-3.5 space-y-2">
          <div className="flex items-start gap-2.5">
            {hasInterests ? (
              <CheckCircle2 className="w-4 h-4 text-[var(--verified)] mt-0.5 shrink-0" />
            ) : (
              <Circle className="w-4 h-4 text-[var(--accent)] mt-0.5 shrink-0" />
            )}
            <div className="flex-1 min-w-0">
              <p className="text-xs sm:text-sm font-semibold">{t('onboarding.step2Title')}</p>
              <p className="text-[11px] text-[var(--text-muted)] mt-0.5">
                {t('onboarding.step2Desc')}
              </p>
            </div>
          </div>
          <div className="flex flex-wrap gap-1.5 pl-6">
            {quickTopics.map((kw) => {
              const selected = selectedInterests.includes(kw);
              return (
                <button
                  key={kw}
                  type="button"
                  disabled={busyTopic === kw}
                  onClick={() => handlePickTopic(kw)}
                  className={`rounded-full px-2.5 py-1 text-[11px] font-medium border cursor-pointer transition ${
                    selected
                      ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                      : 'border-[var(--border)] bg-[var(--surface)] hover:border-[var(--accent)] text-[var(--text)]'
                  }`}
                >
                  {selected ? `✓ ${kw}` : `+ ${kw}`}
                </button>
              );
            })}
          </div>
        </div>

        {/* 步驟 3 與步驟 4：完善關於我 & 邀請第一位好友 */}
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-3.5 flex flex-col justify-between gap-2.5">
            <div className="flex items-start gap-2.5">
              {hasProfileUpdated ? (
                <CheckCircle2 className="w-4 h-4 text-[var(--verified)] mt-0.5 shrink-0" />
              ) : (
                <Circle className="w-4 h-4 text-[var(--accent)] mt-0.5 shrink-0" />
              )}
              <div>
                <p className="text-xs sm:text-sm font-semibold">{t('onboarding.step3Title')}</p>
                <p className="text-[11px] text-[var(--text-muted)] mt-0.5">
                  {t('onboarding.step3Desc')}
                </p>
              </div>
            </div>
            <button
              type="button"
              onClick={onOpenAbout}
              className="self-start ml-6 inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] hover:bg-[var(--surface-muted)] px-3 py-1.5 text-[11px] font-semibold cursor-pointer"
            >
              <User className="w-3.5 h-3.5 text-[var(--accent)]" />
              <span>{t('onboarding.step3Btn')}</span>
            </button>
          </div>

          <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-3.5 flex flex-col justify-between gap-2.5">
            <div className="flex items-start gap-2.5">
              {acceptedPeerCount > 0 ? (
                <CheckCircle2 className="w-4 h-4 text-[var(--verified)] mt-0.5 shrink-0" />
              ) : (
                <Circle className="w-4 h-4 text-[var(--accent)] mt-0.5 shrink-0" />
              )}
              <div>
                <p className="text-xs sm:text-sm font-semibold">{t('onboarding.step4Title')}</p>
                <p className="text-[11px] text-[var(--text-muted)] mt-0.5">
                  {t('onboarding.step4Desc')}
                </p>
              </div>
            </div>
            <div className="flex flex-wrap gap-1.5 ml-6">
              <button
                type="button"
                disabled={sharingInvite}
                onClick={handleQuickShareInvite}
                className="inline-flex items-center gap-1 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-3 py-1.5 text-[11px] font-semibold cursor-pointer disabled:opacity-50"
              >
                <Share2 className="w-3.5 h-3.5" />
                <span>{t('onboarding.shareCardBtn')}</span>
              </button>
              <button
                type="button"
                onClick={onOpenPeers}
                className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] bg-[var(--surface)] hover:bg-[var(--surface-muted)] px-3 py-1.5 text-[11px] font-semibold cursor-pointer"
              >
                <Users className="w-3.5 h-3.5 text-[var(--accent)]" />
                <span>{t('onboarding.openPeersBtn')}</span>
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* 底部切換互動體驗範例 / 收合導覽 */}
      <div className="pt-2 border-t border-[var(--border)] flex flex-wrap items-center justify-between gap-2">
        <button
          type="button"
          onClick={onToggleSandbox}
          className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--bg)] hover:bg-[var(--surface-muted)] px-3 py-1.5 text-xs font-semibold cursor-pointer"
        >
          {sandboxVisible ? (
            <EyeOff className="w-3.5 h-3.5 text-[var(--text-muted)]" />
          ) : (
            <Eye className="w-3.5 h-3.5 text-[var(--accent)]" />
          )}
          <span>
            {sandboxVisible ? t('onboarding.hideSandboxBtn') : t('onboarding.showSandboxBtn')}
          </span>
        </button>

        <button
          type="button"
          onClick={onDismiss}
          className="text-xs font-medium text-[var(--text-muted)] hover:text-[var(--text)] cursor-pointer"
        >
          {t('onboarding.dismissBtn')}
        </button>
      </div>
    </section>
  );
};
