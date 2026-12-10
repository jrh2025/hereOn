import React from 'react';
import { Globe } from 'lucide-react';
import { LOCALE_OPTIONS, useI18n, type Locale } from '../i18n';

interface Props {
  compact?: boolean;
}

export const LanguageSelector: React.FC<Props> = ({ compact = false }) => {
  const { locale, setLocale, t } = useI18n();

  if (compact) {
    return (
      <label
        title={t('app.language')}
        className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs font-medium text-[var(--text-muted)] hover:border-[var(--accent)]/60 cursor-pointer transition shrink-0"
      >
        <Globe className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
        <select
          aria-label={t('app.language')}
          value={locale}
          onChange={(e) => setLocale(e.target.value as Locale)}
          className="bg-transparent outline-none cursor-pointer text-[var(--text)]"
        >
          {LOCALE_OPTIONS.map((opt) => (
            <option key={opt.code} value={opt.code}>
              {opt.label}
            </option>
          ))}
        </select>
      </label>
    );
  }

  return (
    <div className="flex flex-wrap gap-1.5">
      {LOCALE_OPTIONS.map((opt) => {
        const active = locale === opt.code;
        return (
          <button
            key={opt.code}
            type="button"
            onClick={() => setLocale(opt.code)}
            className={`rounded-xl px-3 py-1.5 text-xs font-medium border cursor-pointer transition ${
              active
                ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                : 'border-[var(--border)] text-[var(--text-muted)] hover:bg-[var(--surface-muted)]'
            }`}
          >
            {opt.label}
          </button>
        );
      })}
    </div>
  );
};
