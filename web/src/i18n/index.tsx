import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';
import type { RecommendationReasonItem } from '../types';
import { en } from './locales/en';
import { ja } from './locales/ja';
import { zhCN } from './locales/zh-CN';
import { zhTW, type TranslationKey } from './locales/zh-TW';
import { LOCALE_OPTIONS, LOCALE_STORAGE_KEY, type Locale } from './types';

export type { Locale, TranslationKey };
export { LOCALE_OPTIONS };

const DICTIONARIES: Record<Locale, Record<TranslationKey, string>> = {
  'zh-TW': zhTW,
  en,
  ja,
  'zh-CN': zhCN,
};

function normalizeLocale(raw: string | null | undefined): Locale | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (trimmed === 'zh-TW' || trimmed === 'en' || trimmed === 'ja' || trimmed === 'zh-CN') {
    return trimmed;
  }
  const lower = trimmed.toLowerCase();
  if (lower.startsWith('ja')) return 'ja';
  if (
    lower === 'zh-cn' ||
    lower === 'zh-sg' ||
    lower.startsWith('zh-hans')
  ) {
    return 'zh-CN';
  }
  if (lower.startsWith('zh')) return 'zh-TW';
  if (lower.startsWith('en')) return 'en';
  return null;
}

export function detectInitialLocale(): Locale {
  try {
    const saved = normalizeLocale(localStorage.getItem(LOCALE_STORAGE_KEY));
    if (saved) return saved;
  } catch {
    // ignore storage failures
  }
  if (typeof navigator !== 'undefined') {
    const langs = navigator.languages?.length ? navigator.languages : [navigator.language];
    for (const lang of langs) {
      const matched = normalizeLocale(lang);
      if (matched) return matched;
    }
  }
  return 'en';
}

export function getStoredLocale(): Locale {
  return detectInitialLocale();
}

export function formatText(
  locale: Locale,
  key: TranslationKey,
  vars?: Record<string, string | number>,
): string {
  const dict = DICTIONARIES[locale] ?? zhTW;
  let template = dict[key] ?? zhTW[key] ?? key;
  if (vars) {
    for (const [k, v] of Object.entries(vars)) {
      template = template.split(`{${k}}`).join(String(v));
    }
  }
  return template;
}

export function translateCircleName(locale: Locale, name: string): string {
  switch (name) {
    case '全部':
      return formatText(locale, 'circle.all');
    case '__self__':
      return formatText(locale, 'circle.self');
    case '預設':
      return formatText(locale, 'circle.default');
    case '家人':
      return formatText(locale, 'circle.family');
    case '摯友':
      return formatText(locale, 'circle.closeFriends');
    case '同好':
      return formatText(locale, 'circle.interests');
    default:
      return name;
  }
}

export function translateRecommendationReason(
  locale: Locale,
  text: string,
  item?: RecommendationReasonItem,
): string {
  if (item) {
    switch (item.code) {
      case 'manual_interest':
        return formatText(locale, 'reason.manualInterest', { kw: item.param ?? '' });
      case 'learned_interest':
        return formatText(locale, 'reason.learnedInterest', { kw: item.param ?? '' });
      case 'prefer_video':
        return formatText(locale, 'reason.preferVideo');
      case 'prefer_image':
        return formatText(locale, 'reason.preferImage');
      case 'prefer_text':
        return formatText(locale, 'reason.preferText');
      case 'habit_video':
        return formatText(locale, 'reason.habitVideo');
      case 'habit_image':
        return formatText(locale, 'reason.habitImage');
      case 'close_friend':
        return formatText(locale, 'reason.closeFriend');
      case 'not_interested_penalty':
        return formatText(locale, 'reason.notInterested');
      case 'public_discovery':
        return formatText(locale, 'reason.publicDiscovery');
      case 'recent_latest':
        return formatText(locale, 'reason.recentLatest');
      default:
        break;
    }
  }

  // Fallback mapping for legacy Chinese strings
  const manualMatch = text.match(/^符合自訂興趣「(.+)」$/);
  if (manualMatch) return formatText(locale, 'reason.manualInterest', { kw: manualMatch[1] });
  const learnedMatch = text.match(/^符合近期瀏覽關鍵字「(.+)」$/);
  if (learnedMatch) return formatText(locale, 'reason.learnedInterest', { kw: learnedMatch[1] });
  switch (text) {
    case '影音優先推薦':
      return formatText(locale, 'reason.preferVideo');
    case '相片優先推薦':
      return formatText(locale, 'reason.preferImage');
    case '純文字深度閱讀':
      return formatText(locale, 'reason.preferText');
    case '依你常看影音推薦':
      return formatText(locale, 'reason.habitVideo');
    case '圖文精彩內容':
      return formatText(locale, 'reason.habitImage');
    case '常互動好友':
      return formatText(locale, 'reason.closeFriend');
    case '已依「減少推薦」降權':
      return formatText(locale, 'reason.notInterested');
    case '好友圈公開探索':
      return formatText(locale, 'reason.publicDiscovery');
    case '近期最新動態':
      return formatText(locale, 'reason.recentLatest');
    default:
      return text;
  }
}

export function translateBackendError(locale: Locale, rawMsg: string): string {
  const msg = rawMsg.trim();
  const throttleMatch = msg.match(/請稍候\s*(\d+)\s*秒/);
  if (throttleMatch) {
    return formatText(locale, 'error.throttle', { seconds: throttleMatch[1] });
  }
  if (msg.includes('本機保護密碼錯誤')) return formatText(locale, 'error.wrongPassword');
  if (msg.includes('救援碼不正確')) return formatText(locale, 'error.wrongRecoveryKey');
  if (msg.includes('救援碼格式不正確')) return formatText(locale, 'error.invalidRecoveryFormat');
  if (msg.includes('安全問題答案不正確')) return formatText(locale, 'error.wrongSecurityAnswer');
  if (msg.includes('帳號目前尚未解鎖')) return formatText(locale, 'error.notUnlocked');
  if (msg.includes('「預設」分圈不可刪除')) return formatText(locale, 'error.defaultCircleProtected');
  if (msg.includes('無效的 Hereon 備份檔案格式') || msg.includes('無效的 HereOn 備份檔案格式')) {
    return formatText(locale, 'error.invalidBackupFormat');
  }
  if (msg.includes('備份密碼錯誤或備份檔案已受損')) return formatText(locale, 'error.wrongBackupPassword');
  if (msg.includes('無法識別的連線票券格式')) return formatText(locale, 'error.invalidTicket');
  if (msg.includes('找不到欲刪除的私訊')) return formatText(locale, 'error.dmNotFound');
  return rawMsg;
}

export function formatRelativeTimeForLocale(locale: Locale, ts: number): string {
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - ts);
  if (diff < 60) return formatText(locale, 'time.justNow');
  if (diff < 3600) return formatText(locale, 'time.minutesAgo', { n: Math.floor(diff / 60) });
  if (diff < 86400) return formatText(locale, 'time.hoursAgo', { n: Math.floor(diff / 3600) });
  const opt = LOCALE_OPTIONS.find((o) => o.code === locale) ?? LOCALE_OPTIONS[0];
  return new Date(ts * 1000).toLocaleString(opt.intlLocale, {
    month: 'numeric',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

interface I18nContextValue {
  locale: Locale;
  intlLocale: string;
  setLocale: (next: Locale) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
  formatDateTime: (unixSec: number) => string;
  formatRelativeTime: (unixSec: number) => string;
  translateCircle: (name: string) => string;
  translateReason: (text: string, item?: RecommendationReasonItem) => string;
  translateError: (msg: string) => string;
}

const I18nContext = createContext<I18nContextValue | null>(null);

export const I18nProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [locale, setLocaleState] = useState<Locale>(() => detectInitialLocale());

  const option = useMemo(
    () => LOCALE_OPTIONS.find((o) => o.code === locale) ?? LOCALE_OPTIONS[0],
    [locale],
  );

  useEffect(() => {
    document.documentElement.lang = option.htmlLang;
    document.title = formatText(locale, 'app.title');
    try {
      localStorage.setItem(LOCALE_STORAGE_KEY, locale);
    } catch {
      // ignore storage errors
    }
  }, [locale, option.htmlLang]);

  const setLocale = useCallback((next: Locale) => {
    setLocaleState(next);
  }, []);

  const t = useCallback(
    (key: TranslationKey, vars?: Record<string, string | number>) => formatText(locale, key, vars),
    [locale],
  );

  const formatDateTime = useCallback(
    (unixSec: number) => new Date(unixSec * 1000).toLocaleString(option.intlLocale),
    [option.intlLocale],
  );

  const formatRelativeTime = useCallback(
    (unixSec: number) => formatRelativeTimeForLocale(locale, unixSec),
    [locale],
  );

  const translateCircle = useCallback(
    (name: string) => translateCircleName(locale, name),
    [locale],
  );

  const translateReason = useCallback(
    (text: string, item?: RecommendationReasonItem) =>
      translateRecommendationReason(locale, text, item),
    [locale],
  );

  const translateError = useCallback(
    (msg: string) => translateBackendError(locale, msg),
    [locale],
  );

  const value = useMemo<I18nContextValue>(
    () => ({
      locale,
      intlLocale: option.intlLocale,
      setLocale,
      t,
      formatDateTime,
      formatRelativeTime,
      translateCircle,
      translateReason,
      translateError,
    }),
    [
      locale,
      option.intlLocale,
      setLocale,
      t,
      formatDateTime,
      formatRelativeTime,
      translateCircle,
      translateReason,
      translateError,
    ],
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
};

export function useI18n(): I18nContextValue {
  const ctx = useContext(I18nContext);
  if (!ctx) {
    throw new Error('useI18n must be used within I18nProvider');
  }
  return ctx;
}
