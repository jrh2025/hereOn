import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { api } from '../api';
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

describe('api 用戶端請求層', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createMemoryStorage({ [LOCALE_STORAGE_KEY]: 'en' }));
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('應自動附加 X-HereOn-CSRF 標頭與 credentials/cache 安全選項', async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ initialized: true, unlocked: true }), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    );
    vi.stubGlobal('fetch', fetchMock);

    const status = await api.getStatus();
    expect(status).toEqual({ initialized: true, unlocked: true });
    expect(fetchMock).toHaveBeenCalledTimes(1);

    const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('/api/status');
    expect(init.credentials).toBe('include');
    expect(init.cache).toBe('no-store');
    expect(new Headers(init.headers).get('X-HereOn-CSRF')).toBe('1');
  });

  it('HTTP 204 回應應正常解析為 undefined', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);

    const res = await api.lockIdentity();
    expect(res).toBeUndefined();

    const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('/api/identity/lock');
    expect(init.method).toBe('POST');
    expect(new Headers(init.headers).get('X-HereOn-CSRF')).toBe('1');
  });

  it('應依當前語系翻譯後端 JSON 錯誤訊息', async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ error: '本機保護密碼錯誤' }), {
        status: 401,
        headers: { 'Content-Type': 'application/json' },
      }),
    );
    vi.stubGlobal('fetch', fetchMock);

    await expect(api.unlockIdentity('wrong')).rejects.toThrow(
      'Incorrect local password. Cannot unlock private key.',
    );
  });

  it('非 JSON 錯誤回應應回退顯示本地化 HTTP 狀態碼訊息', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response('Bad Gateway', { status: 502 }));
    vi.stubGlobal('fetch', fetchMock);

    await expect(api.getStatus()).rejects.toThrow('Request failed (HTTP 502)');
  });
});
