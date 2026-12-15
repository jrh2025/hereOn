import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  INVITE_LANDING_BASE_URL,
  buildShareInviteUrl,
  getSandboxPreference,
  isOnboardingDismissed,
  setOnboardingDismissed,
  setSandboxPreference,
  shouldShowSandbox,
} from '../onboarding';

function createMemoryStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (k: string) => map.get(k) ?? null,
    key: (i: number) => Array.from(map.keys())[i] ?? null,
    removeItem: (k: string) => {
      map.delete(k);
    },
    setItem: (k: string, v: string) => {
      map.set(k, v);
    },
  };
}

describe('onboarding 與互動沙盒控制工具', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('buildShareInviteUrl 應將票券與暱稱安全放在 URL #fragment 內避免送出伺服器', () => {
    const url = buildShareInviteUrl('hereon1:abc_123-XYZ', '小美 & Alice');
    expect(url.startsWith(`${INVITE_LANDING_BASE_URL}#`)).toBe(true);
    expect(url).not.toContain('?ticket=');
    const fragment = url.split('#')[1];
    const params = new URLSearchParams(fragment);
    expect(params.get('ticket')).toBe('hereon1:abc_123-XYZ');
    expect(params.get('name')).toBe('小美 & Alice');
  });

  it('shouldShowSandbox 應依偏好設定與好友／貼文狀態正確退場', () => {
    expect(shouldShowSandbox('auto', 0, 0)).toBe(true);
    expect(shouldShowSandbox('auto', 1, 0)).toBe(false);
    expect(shouldShowSandbox('auto', 0, 1)).toBe(false);
    expect(shouldShowSandbox('off', 0, 0)).toBe(false);
    expect(shouldShowSandbox('on', 3, 10)).toBe(true);
  });

  it('應能正確讀寫 localStorage 中的新手導覽與沙盒偏好', () => {
    vi.stubGlobal('localStorage', createMemoryStorage());
    expect(isOnboardingDismissed()).toBe(false);
    expect(getSandboxPreference()).toBe('auto');

    setOnboardingDismissed(true);
    setSandboxPreference('off');
    expect(isOnboardingDismissed()).toBe(true);
    expect(getSandboxPreference()).toBe('off');

    setOnboardingDismissed(false);
    setSandboxPreference('on');
    expect(isOnboardingDismissed()).toBe(false);
    expect(getSandboxPreference()).toBe('on');
  });
});
