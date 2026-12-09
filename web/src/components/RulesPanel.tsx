import React, { useState } from 'react';
import { Filter, Plus, SlidersHorizontal, Trash2 } from 'lucide-react';
import { api } from '../api';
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
  const [ruleType, setRuleType] = useState<'mute_keyword' | 'pin_keyword' | 'media_only'>('mute_keyword');
  const [pattern, setPattern] = useState('');

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    if (ruleType !== 'media_only' && !pattern.trim()) return;
    await api.addFilter(ruleType, ruleType === 'media_only' ? '僅看圖影' : pattern.trim());
    setPattern('');
    onChanged();
  };

  const labelForType = (t: string) => {
    if (t === 'mute_keyword') return '靜音關鍵字';
    if (t === 'pin_keyword') return '置頂關鍵字';
    if (t === 'media_only') return '只看圖影貼文';
    return t;
  };

  return (
    <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4 space-y-3">
      <div className="flex items-center justify-between gap-2">
        <h3 className="font-bold text-sm flex items-center gap-1.5">
          <SlidersHorizontal className="w-4 h-4 text-[var(--accent)]" />
          動態顯示偏好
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
          {bypassRules ? '已暫時顯示全部' : '先看全部貼文'}
        </button>
      </div>

      <p className="text-[11px] text-[var(--text-muted)] leading-relaxed">
        你可以自由決定不想看到的字詞，或讓特定主題自動置頂
        {filteredOutCount > 0 ? `（目前已幫你隱藏 ${filteredOutCount} 則）` : ''}。
      </p>

      <form onSubmit={handleAdd} className="space-y-2">
        <div className="flex gap-1.5">
          <select
            value={ruleType}
            onChange={(e) => setRuleType(e.target.value as typeof ruleType)}
            className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs outline-none"
          >
            <option value="mute_keyword">靜音關鍵字</option>
            <option value="pin_keyword">置頂關鍵字</option>
            <option value="media_only">只看含相片/影片</option>
          </select>
          {ruleType !== 'media_only' && (
            <input
              type="text"
              value={pattern}
              onChange={(e) => setPattern(e.target.value)}
              placeholder="關鍵字…"
              className="flex-1 min-w-0 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs outline-none focus:border-[var(--accent)]"
            />
          )}
          <button
            type="submit"
            className="rounded-xl bg-[var(--accent)] text-white px-2.5 py-1.5 text-xs font-medium cursor-pointer inline-flex items-center gap-1 shrink-0"
          >
            <Plus className="w-3.5 h-3.5" />
            新增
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
                    {r.rule_type === 'media_only' ? '僅顯示多媒體' : r.pattern}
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
          目前沒有過濾規則，所有好友動態都會完整顯示。
        </div>
      )}
    </div>
  );
};
