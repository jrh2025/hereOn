import React, { useCallback, useEffect, useState } from 'react';
import { Brain, Plus, Sparkles, Trash2, X } from 'lucide-react';
import { api } from '../api';
import type { AppSettings, RecommenderProfile } from '../types';

interface Props {
  settings: AppSettings;
  onSettingsUpdated: (next: AppSettings) => void;
  onChanged: () => void;
  onToast: (msg: string) => void;
}

const HOT_TOPICS = ['旅遊', '美食', '攝影', '音樂', '電影', '運動', '科技', '寵物', '生活日常', '閱讀學習'];

export const RecommendTuner: React.FC<Props> = ({
  settings,
  onSettingsUpdated,
  onChanged,
  onToast,
}) => {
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
    onToast('已加入你的興趣關鍵字');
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
            調整推薦喜好
          </h3>
          <p className="text-[11px] text-[var(--text-muted)] mt-0.5 leading-relaxed">
            完全依你在手機／電腦上的習慣挑選喜歡的內容，不送出任何隱私，想改就能立刻調。
          </p>
        </div>
      </div>

      {/* 本機習慣學習開關與媒體偏好 */}
      <div className="space-y-3 rounded-2xl bg-[var(--bg)] p-3.5">
        <label className="flex items-center justify-between gap-2 cursor-pointer">
          <div>
            <p className="text-xs font-semibold flex items-center gap-1.5">
              <Brain className="w-3.5 h-3.5 text-[var(--verified)]" />
              自動記住我常看的內容類型
            </p>
            <p className="text-[11px] text-[var(--text-muted)]">
              看圖、播放影片、搜尋與按讚都會幫推薦越來越準（目前累積 {profile?.total_signals ?? 0} 次互動）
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
          <p className="text-[11px] text-[var(--text-muted)] mb-1.5">內容媒體偏好：</p>
          <div className="flex flex-wrap gap-1.5">
            {(
              [
                { id: 'balanced', label: '均衡混合' },
                { id: 'video', label: '影音優先' },
                { id: 'image', label: '相片優先' },
                { id: 'text', label: '純文字閱讀' },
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
        <p className="text-xs font-semibold">自訂排序權重（即時影響「為你推薦」）</p>
        {(
          [
            { key: 'rec_interest_weight', label: '關鍵字與興趣匹配', val: settings.rec_interest_weight },
            { key: 'rec_media_weight', label: '影音與圖文偏好', val: settings.rec_media_weight },
            { key: 'rec_affinity_weight', label: '常互動好友親密度', val: settings.rec_affinity_weight },
            { key: 'rec_freshness_weight', label: '時間新鮮度', val: settings.rec_freshness_weight },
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
        <p className="text-xs font-semibold">點選或新增你感興趣的主題</p>
        <div className="flex flex-wrap gap-1.5">
          {HOT_TOPICS.map((topic) => {
            const added = manualInterests.some((i) => i.keyword === topic);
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
            placeholder="輸入興趣詞（例如：攝影、咖啡、登山）"
            className="flex-1 min-w-0 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3 py-1.5 text-xs outline-none focus:border-[var(--accent)]"
          />
          <button
            type="submit"
            className="rounded-xl bg-[var(--accent)] text-white px-3 py-1.5 text-xs font-medium cursor-pointer inline-flex items-center gap-1 shrink-0"
          >
            <Plus className="w-3.5 h-3.5" />
            加入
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
          <p className="text-xs font-semibold">系統觀察到你最近常看的主題（{learnedInterests.length}）</p>
          {learnedInterests.length > 0 && (
            <button
              type="button"
              onClick={async () => {
                await api.clearRecommendHistory();
                loadProfile();
                onChanged();
                onToast('已清空最近觀看紀錄，可重新累積新的喜好');
              }}
              className="inline-flex items-center gap-1 text-[11px] text-red-600 hover:underline cursor-pointer"
            >
              <Trash2 className="w-3 h-3" />
              清空學習紀錄
            </button>
          )}
        </div>
        {learnedInterests.length === 0 ? (
          <p className="text-[11px] text-[var(--text-muted)]">
            平常多看影片、點開相片或對喜歡的貼文按讚，這裡就會出現適合你的推薦主題。
          </p>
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
