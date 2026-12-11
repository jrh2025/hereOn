import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  detectInitialLocale,
  formatRelativeTimeForLocale,
  formatText,
  translateBackendError,
  translateCircleName,
  translateRecommendationReason,
} from '../i18n';
import { LOCALE_STORAGE_KEY } from '../i18n/types';

function createMemoryStorage(initial: Record<string, string> = {}): Storage {
  const store = new Map<string, string>(Object.entries(initial));
  return {
    get length() {
      return store.size;
    },
    clear: () => store.clear(),
    getItem: (key: string) => store.get(key) ?? null,
    key: (index: number) => Array.from(store.keys())[index] ?? null,
    removeItem: (key: string) => {
      store.delete(key);
    },
    setItem: (key: string, value: string) => {
      store.set(key, value);
    },
  };
}

describe('i18n 核心工具函式', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it('應能在四國語言下正確套用模板與佔位符', () => {
    expect(formatText('zh-TW', 'error.httpStatus', { status: 403 })).toBe('請求失敗（HTTP 403）');
    expect(formatText('en', 'error.httpStatus', { status: 403 })).toBe('Request failed (HTTP 403)');
    expect(formatText('ja', 'error.httpStatus', { status: 403 })).toBe('リクエスト失敗（HTTP 403）');
    expect(formatText('zh-CN', 'error.httpStatus', { status: 403 })).toBe('请求失败（HTTP 403）');
    expect(formatText('en', 'error.throttle', { seconds: 15 })).toBe(
      'Too many attempts. Please wait 15 seconds before trying again.',
    );
  });

  it('應能正確翻譯內建好友分圈並保留自訂分圈名稱', () => {
    expect(translateCircleName('en', '全部')).toBe('All');
    expect(translateCircleName('en', '__self__')).toBe('My Posts');
    expect(translateCircleName('en', '預設')).toBe('Default');
    expect(translateCircleName('en', '家人')).toBe('Family');
    expect(translateCircleName('en', '摯友')).toBe('Close Friends');
    expect(translateCircleName('en', '同好')).toBe('Interests');
    expect(translateCircleName('ja', '全部')).toBe('すべて');
    expect(translateCircleName('zh-CN', '摯友')).toBe('挚友');
    expect(translateCircleName('en', '讀書會')).toBe('讀書會');
  });

  it('應支援結構化推薦理由與舊版中文回退字串', () => {
    expect(
      translateRecommendationReason('en', '', { code: 'manual_interest', param: 'Rust' }),
    ).toBe('Matches your topic “Rust”');
    expect(
      translateRecommendationReason('ja', '', { code: 'manual_interest', param: 'P2P' }),
    ).toBe('設定した興味「P2P」に一致');
    expect(
      translateRecommendationReason('zh-CN', '', { code: 'learned_interest', param: '去中心化' }),
    ).toBe('匹配近期浏览关键词“去中心化”');
    expect(translateRecommendationReason('en', '', { code: 'prefer_video' })).toBe(
      'Video priority preference',
    );
    expect(translateRecommendationReason('en', '', { code: 'close_friend' })).toBe(
      'Frequent interaction',
    );
    expect(translateRecommendationReason('en', '', { code: 'public_discovery' })).toBe(
      'Friends-of-friends discovery',
    );

    // 舊版後端純文字相容回退
    expect(translateRecommendationReason('en', '符合自訂興趣「SQLite」')).toBe(
      'Matches your topic “SQLite”',
    );
    expect(translateRecommendationReason('en', '好友圈公開探索')).toBe(
      'Friends-of-friends discovery',
    );
    expect(translateRecommendationReason('en', '自訂文字')).toBe('自訂文字');
  });

  it('應能轉換後端錯誤訊息並擷取限流等待秒數', () => {
    expect(translateBackendError('en', '登入保護：嘗試過於頻繁，請稍候 45 秒後再試')).toBe(
      'Too many attempts. Please wait 45 seconds before trying again.',
    );
    expect(translateBackendError('ja', '請稍候 12 秒')).toBe(
      '試行回数が多すぎます。12 秒後に再度お試しください。',
    );
    expect(translateBackendError('en', '本機保護密碼錯誤')).toBe(
      'Incorrect local password. Cannot unlock private key.',
    );
    expect(translateBackendError('en', '救援碼不正確')).toBe(
      'Incorrect recovery key. Cannot unlock identity.',
    );
    expect(translateBackendError('en', '「預設」分圈不可刪除')).toBe(
      'The Default circle cannot be deleted.',
    );
    expect(translateBackendError('en', '找不到欲刪除的私訊')).toBe('Direct message not found.');
    expect(translateBackendError('en', 'Custom error detail')).toBe('Custom error detail');
  });

  it('應依目前時間計算相對時間格式', () => {
    vi.useFakeTimers();
    const nowSec = 1_700_000_000;
    vi.setSystemTime(nowSec * 1000);

    expect(formatRelativeTimeForLocale('zh-TW', nowSec - 10)).toBe('剛剛');
    expect(formatRelativeTimeForLocale('en', nowSec - 10)).toBe('Just now');
    expect(formatRelativeTimeForLocale('ja', nowSec - 10)).toBe('たった今');
    expect(formatRelativeTimeForLocale('en', nowSec - 5 * 60)).toBe('5m ago');
    expect(formatRelativeTimeForLocale('zh-TW', nowSec - 3 * 3600)).toBe('3 小時前');
  });

  it('應依 localStorage 與瀏覽器語系決定預設語言', () => {
    vi.stubGlobal('localStorage', createMemoryStorage({ [LOCALE_STORAGE_KEY]: 'ja' }));
    vi.stubGlobal('navigator', { languages: ['en-US'], language: 'en-US' });
    expect(detectInitialLocale()).toBe('ja');

    vi.stubGlobal('localStorage', createMemoryStorage());
    vi.stubGlobal('navigator', { languages: ['zh-Hans-CN'], language: 'zh-Hans-CN' });
    expect(detectInitialLocale()).toBe('zh-CN');

    vi.stubGlobal('navigator', { languages: ['zh-Hant-TW'], language: 'zh-Hant-TW' });
    expect(detectInitialLocale()).toBe('zh-TW');

    vi.stubGlobal('navigator', { languages: ['ja-JP'], language: 'ja-JP' });
    expect(detectInitialLocale()).toBe('ja');

    vi.stubGlobal('navigator', { languages: ['fr-FR'], language: 'fr-FR' });
    expect(detectInitialLocale()).toBe('en');
  });
});
