export type Locale = 'zh-TW' | 'en' | 'ja' | 'zh-CN';

export interface LocaleOption {
  code: Locale;
  label: string;
  htmlLang: string;
  intlLocale: string;
}

export const LOCALE_OPTIONS: readonly LocaleOption[] = [
  { code: 'zh-TW', label: '繁體中文', htmlLang: 'zh-Hant', intlLocale: 'zh-TW' },
  { code: 'en', label: 'English', htmlLang: 'en', intlLocale: 'en-US' },
  { code: 'ja', label: '日本語', htmlLang: 'ja', intlLocale: 'ja-JP' },
  { code: 'zh-CN', label: '简体中文', htmlLang: 'zh-Hans', intlLocale: 'zh-CN' },
] as const;

export const LOCALE_STORAGE_KEY = 'hereon_locale';
