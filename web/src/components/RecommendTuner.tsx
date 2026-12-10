import React, { useCallback, useEffect, useState } from 'react';
import { Brain, Plus, Sparkles, Trash2, X } from 'lucide-react';
import { api } from '../api';
import { useI18n } from '../i18n';
import type { AppSettings, RecommenderProfile } from '../types';

interface Props {
  settings: AppSettings;
  onSettingsUpdated: (next: AppSettings) => void;
  onChanged: () => void;
  onToast: (msg: string) => void;
}

export const RecommendTuner: React.FC<Props> = ({
  settings,
  onSettingsUpdated,
  onChanged,
  onToast,
}) => {
  const { t } = useI18n();
  const hotTopics = t('tuner.hotTopics').split(',').filter(Boolean);
  const [profile, setProfile] = useState<RecommenderProfile | null>(null);
  const [kwInput, setKwInput] = useState('');

  const loadProfile = useCallback(() => {
    api
      .getRecommendProfile()
      .then(setProfile)
      .catch(() => {});
  }, []);

  useEffect(() => {
    loadProfile();
  }, [loadProfile]);

  const manualInterests = profile?.interests.filter((i) => i.source === 'manual') ?? [];
  const learnedInterests = profile?.interests.filter((i) => i.source === 'learned') ?? [];

  const handleAddInterest = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!kwInput.trim()) return;
    await api.addRecommendInterest(kwInput.trim(), 2.5);
    setKwInput('');
    loadProfile();
    onChanged();
    onToast(t('tuner.addedToast'));
  };

  const handleSaveWeights = async (partial: Partial<AppSettings>) => {
    const next = await api.updateSettings({ ...settings, ...partial });
    onSettingsUpdated(next);
    loadProfile();
    onChanged();
  };

  return (
    <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4 sm:p-5 space-y-4">
      <div className="flex items-start justify-between gap-2">
        <div>
          <h3 className="font-bold text-sm sm:text-base flex items-center gap-1.5">
            <Sparkles className="w-4 h-4 text-[var(--accent)]" />
            {t('tuner.title')}
          </h3>
          <p className="text-[11px] text-[var(--text-muted)] mt-0.5 leading-relaxed">
            {t('tuner.subtitle')}
          </p>
        </div>
      </div>

      {/* 本機習慣學習開關與媒體偏好 */}
      <div className="space-y-3 rounded-2xl bg-[var(--bg)] p-3.5">
        <label className="flex items-center justify-between gap-2 cursor-pointer">
          <div>
            <p className="text-xs font-semibold flex items-center gap-1.5">
              <Brain className="w-3.5 h-3.5 text-[var(--verified)]" />
              {t('tuner.learningTitle')}
            </p>
            <p className="text-[11px] text-[var(--text-muted)]">
              {t('tuner.learningDesc', { count: profile?.total_signals ?? 0 })}
            </p>
          </div>
          <input
            type="checkbox"
            checked={settings.learning_enabled}
            onChange={() =>
              handleSaveWeights({ learning_enabled: !settings.learning_enabled })
            }
            className="h-4 w-4 accent-[var(--accent)] cursor-pointer"
          />
        </label>

        <div className="pt-2 border-t border-[var(--border)]">
          <p className="text-[11px] text-[var(--text-muted)] mb-1.5">{t('tuner.mediaPrefLabel')}</p>
          <div className="flex flex-wrap gap-1.5">
            {(
              [
                { id: 'balanced', label: t('tuner.mediaBalanced') },
                { id: 'video', label: t('tuner.mediaVideo') },
                { id: 'image', label: t('tuner.mediaImage') },
                { id: 'text', label: t('tuner.mediaText') },
              ] as const
            ).map((opt) => (
              <button
                key={opt.id}
                type="button"
                onClick={() => handleSaveWeights({ preferred_media: opt.id })}
                className={`rounded-full px-3 py-1 text-xs border cursor-pointer transition ${
                  settings.preferred_media === opt.id
                    ? 'border-[var(--accent)] bg-[var(--accent)] text-white font-medium'
                    : 'border-[var(--border)] text-[var(--text-muted)]'
                }`}
              >
                {opt.label}
              </button>
            ))}
          </div>
        </div>
      </div>

      {/* 四維度白箱權重滑桿 */}
      <div className="space-y-2.5">
        <p className="text-xs font-semibold">{t('tuner.weightsTitle')}</p>
        {(
          [
            { key: 'rec_interest_weight', label: t('tuner.weightInterest'), val: settings.rec_interest_weight },
            { key: 'rec_media_weight', label: t('tuner.weightMedia'), val: settings.rec_media_weight },
            { key: 'rec_affinity_weight', label: t('tuner.weightAffinity'), val: settings.rec_affinity_weight },
            { key: 'rec_freshness_weight', label: t('tuner.weightFreshness'), val: settings.rec_freshness_weight },
          ] as const
        ).map((item) => (
          <div key={item.key} className="space-y-1">
            <div className="flex justify-between text-[11px]">
              <span className="text-[var(--text-muted)]">{item.label}</span>
              <span className="font-mono font-semibold">{item.val.toFixed(1)}×</span>
            </div>
            <input
              type="range"
              min={0}
              max={3}
              step={0.1}
              value={item.val}
              onChange={(e) =>
                handleSaveWeights({ [item.key]: Number(e.target.value) } as Partial<AppSettings>)
              }
              className="w-full accent-[var(--accent)] cursor-pointer"
            />
          </div>
        ))}
      </div>

      {/* 手動設定興趣關鍵字 */}
      <div className="space-y-2 pt-2 border-t border-[var(--border)]">
        <p className="text-xs font-semibold">{t('tuner.topicsTitle')}</p>
        <div className="flex flex-wrap gap-1.5">
          {hotTopics.map((topic) => {
            const added = manualInterests.some((i) => i.keyword === topic.toLowerCase());
            return (
              <button
                key={topic}
                type="button"
                onClick={async () => {
                  if (added) {
                    await api.deleteRecommendInterest(topic);
                  } else {
                    await api.addRecommendInterest(topic, 2.5);
                  }
                  loadProfile();
                  onChanged();
                }}
                className={`rounded-full px-2.5 py-1 text-xs border cursor-pointer transition ${
                  added
                    ? 'border-[var(--accent)] bg-[var(--accent)] text-white font-medium'
                    : 'border-[var(--border)] bg-[var(--bg)] text-[var(--text-muted)] hover:border-[var(--accent)]/50'
                }`}
              >
                {added ? `✓ ${topic}` : `+ ${topic}`}
              </button>
            );
          })}
        </div>
        <form onSubmit={handleAddInterest} className="flex gap-1.5">
          <input
            type="text"
            value={kwInput}
            onChange={(e) => setKwInput(e.target.value)}
            placeholder={t('tuner.topicPlaceholder')}
            className="flex-1 min-w-0 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3 py-1.5 text-xs outline-none focus:border-[var(--accent)]"
          />
          <button
            type="submit"
            className="rounded-xl bg-[var(--accent)] text-white px-3 py-1.5 text-xs font-medium cursor-pointer inline-flex items-center gap-1 shrink-0"
          >
            <Plus className="w-3.5 h-3.5" />
            {t('tuner.addBtn')}
          </button>
        </form>
        {manualInterests.length > 0 && (
          <div className="flex flex-wrap gap-1.5 pt-1">
            {manualInterests.map((i) => (
              <span
                key={i.keyword}
                className="inline-flex items-center gap-1 rounded-full bg-[var(--accent)]/12 text-[var(--accent)] px-2.5 py-1 text-xs font-medium"
              >
                #{i.keyword}
                <button
                  type="button"
                  onClick={async () => {
                    await api.deleteRecommendInterest(i.keyword);
                    loadProfile();
                    onChanged();
                  }}
                  className="hover:opacity-70 cursor-pointer"
                >
                  <X className="w-3 h-3" />
                </button>
              </span>
            ))}
          </div>
        )}
      </div>

      {/* 透明展示學到的瀏覽習慣關鍵字 */}
      <div className="space-y-2 pt-2 border-t border-[var(--border)]">
        <div className="flex items-center justify-between gap-2">
          <p className="text-xs font-semibold">
            {t('tuner.learnedTitle', { count: learnedInterests.length })}
          </p>
          {learnedInterests.length > 0 && (
            <button
              type="button"
              onClick={async () => {
                await api.clearRecommendHistory();
                loadProfile();
                onChanged();
                onToast(t('tuner.clearHistoryToast'));
              }}
              className="inline-flex items-center gap-1 text-[11px] text-red-600 hover:underline cursor-pointer"
            >
              <Trash2 className="w-3 h-3" />
              {t('tuner.clearHistory')}
            </button>
          )}
        </div>
        {learnedInterests.length === 0 ? (
          <p className="text-[11px] text-[var(--text-muted)]">{t('tuner.learnedEmpty')}</p>
        ) : (
          <div className="flex flex-wrap gap-1.5">
            {learnedInterests.slice(0, 18).map((i) => (
              <span
                key={i.keyword}
                className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] border ${
                  i.weight < 0
                    ? 'border-red-300 text-red-600 bg-red-500/5'
                    : 'border-[var(--border)] bg-[var(--bg)] text-[var(--text-muted)]'
                }`}
              >
                <span>
                  {i.keyword} ({i.weight > 0 ? `+${i.weight.toFixed(1)}` : i.weight.toFixed(1)})
                </span>
                <button
                  type="button"
                  onClick={async () => {
                    await api.deleteRecommendInterest(i.keyword);
                    loadProfile();
                    onChanged();
                  }}
                  className="hover:text-red-600 cursor-pointer"
                >
                  <X className="w-3 h-3" />
                </button>
              </span>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
