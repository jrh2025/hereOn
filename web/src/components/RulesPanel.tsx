import React, { useState } from 'react';
import { Filter, Plus, SlidersHorizontal, Trash2 } from 'lucide-react';
import { api } from '../api';
import { useI18n } from '../i18n';
import type { FilterRule } from '../types';

interface Props {
  rules: FilterRule[];
  bypassRules: boolean;
  filteredOutCount: number;
  onToggleBypass: () => void;
  onChanged: () => void;
}

export const RulesPanel: React.FC<Props> = ({
  rules,
  bypassRules,
  filteredOutCount,
  onToggleBypass,
  onChanged,
}) => {
  const { t } = useI18n();
  const [ruleType, setRuleType] = useState<'mute_keyword' | 'pin_keyword' | 'media_only'>('mute_keyword');
  const [pattern, setPattern] = useState('');

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    if (ruleType !== 'media_only' && !pattern.trim()) return;
    await api.addFilter(ruleType, ruleType === 'media_only' ? t('rules.mediaOnlyToken') : pattern.trim());
    setPattern('');
    onChanged();
  };

  const labelForType = (type: string) => {
    if (type === 'mute_keyword') return t('rules.muteKeyword');
    if (type === 'pin_keyword') return t('rules.pinKeyword');
    if (type === 'media_only') return t('rules.mediaOnlyShort');
    return type;
  };

  return (
    <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4 space-y-3">
      <div className="flex items-center justify-between gap-2">
        <h3 className="font-bold text-sm flex items-center gap-1.5">
          <SlidersHorizontal className="w-4 h-4 text-[var(--accent)]" />
          {t('rules.title')}
        </h3>
        <button
          type="button"
          onClick={onToggleBypass}
          className={`rounded-full px-2.5 py-1 text-[11px] font-medium border cursor-pointer ${
            bypassRules
              ? 'border-amber-500 bg-amber-500/15 text-amber-700 dark:text-amber-300'
              : 'border-[var(--border)] text-[var(--text-muted)]'
          }`}
        >
          {bypassRules ? t('rules.bypassed') : t('rules.bypassBtn')}
        </button>
      </div>

      <p className="text-[11px] text-[var(--text-muted)] leading-relaxed">
        {t('rules.desc')}
        {filteredOutCount > 0 ? t('rules.descFiltered', { count: filteredOutCount }) : ''}
      </p>

      <form onSubmit={handleAdd} className="space-y-2">
        <div className="flex gap-1.5">
          <select
            value={ruleType}
            onChange={(e) => setRuleType(e.target.value as typeof ruleType)}
            className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs outline-none"
          >
            <option value="mute_keyword">{t('rules.muteKeyword')}</option>
            <option value="pin_keyword">{t('rules.pinKeyword')}</option>
            <option value="media_only">{t('rules.mediaOnly')}</option>
          </select>
          {ruleType !== 'media_only' && (
            <input
              type="text"
              value={pattern}
              onChange={(e) => setPattern(e.target.value)}
              placeholder={t('rules.keywordPlaceholder')}
              className="flex-1 min-w-0 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs outline-none focus:border-[var(--accent)]"
            />
          )}
          <button
            type="submit"
            className="rounded-xl bg-[var(--accent)] text-white px-2.5 py-1.5 text-xs font-medium cursor-pointer inline-flex items-center gap-1 shrink-0"
          >
            <Plus className="w-3.5 h-3.5" />
            {t('common.add')}
          </button>
        </div>
      </form>

      {rules.length > 0 && (
        <div className="space-y-1.5 pt-1">
          {rules.map((r) => (
            <div
              key={r.rule_id}
              className="flex items-center justify-between gap-2 rounded-xl bg-[var(--bg)] px-2.5 py-1.5 text-xs"
            >
              <label className="flex items-center gap-2 min-w-0 cursor-pointer">
                <input
                  type="checkbox"
                  checked={r.enabled}
                  onChange={async () => {
                    await api.toggleFilter(r.rule_id);
                    onChanged();
                  }}
                  className="accent-[var(--accent)]"
                />
                <span className="truncate">
                  <span className="text-[var(--text-muted)] mr-1">
                    [{labelForType(r.rule_type)}]
                  </span>
                  <span className={r.enabled ? 'font-medium' : 'line-through text-[var(--text-muted)]'}>
                    {r.rule_type === 'media_only' ? t('rules.mediaOnlyLabel') : r.pattern}
                  </span>
                </span>
              </label>
              <button
                type="button"
                onClick={async () => {
                  await api.deleteFilter(r.rule_id);
                  onChanged();
                }}
                className="p-1 text-[var(--text-muted)] hover:text-red-600 cursor-pointer shrink-0"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </div>
          ))}
        </div>
      )}

      {rules.length === 0 && (
        <div className="flex items-center gap-1.5 text-[11px] text-[var(--text-muted)] pt-1">
          <Filter className="w-3.5 h-3.5" />
          {t('rules.empty')}
        </div>
      )}
    </div>
  );
};
