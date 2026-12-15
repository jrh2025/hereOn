/**
 * HereOn 首次使用引導、互動體驗沙盒偏好與隱私優先網頁邀請連結工具模組。
 */

export const INVITE_LANDING_BASE_URL = 'https://jrh2025.github.io/hereOn/invite.html';
export const PRIVACY_POLICY_URL = 'https://jrh2025.github.io/hereOn/privacy-policy.html';

const ONBOARDING_DISMISSED_KEY = 'hereon_onboarding_dismissed_v1';
const SANDBOX_PREF_KEY = 'hereon_sandbox_pref_v1';

export type SandboxPreference = 'auto' | 'on' | 'off';

/**
 * 產生可點擊的網頁邀請著陸頁 URL，將票券與暱稱置於 `#fragment` 中以確保僅於接收端瀏覽器本機解析。
 */
export function buildShareInviteUrl(ticket: string, displayName: string): string {
  const cleanTicket = ticket.trim();
  const cleanName = displayName.trim();
  const params = new URLSearchParams();
  params.set('ticket', cleanTicket);
  if (cleanName) {
    params.set('name', cleanName);
  }
  return `${INVITE_LANDING_BASE_URL}#${params.toString()}`;
}

export function isOnboardingDismissed(): boolean {
  try {
    return localStorage.getItem(ONBOARDING_DISMISSED_KEY) === '1';
  } catch {
    return false;
  }
}

export function setOnboardingDismissed(dismissed: boolean): void {
  try {
    if (dismissed) {
      localStorage.setItem(ONBOARDING_DISMISSED_KEY, '1');
    } else {
      localStorage.removeItem(ONBOARDING_DISMISSED_KEY);
    }
  } catch {
    // 忽略儲存例外
  }
}

export function getSandboxPreference(): SandboxPreference {
  try {
    const val = localStorage.getItem(SANDBOX_PREF_KEY);
    if (val === 'on' || val === 'off' || val === 'auto') {
      return val;
    }
  } catch {
    // 忽略讀取例外
  }
  return 'auto';
}

export function setSandboxPreference(pref: SandboxPreference): void {
  try {
    localStorage.setItem(SANDBOX_PREF_KEY, pref);
  } catch {
    // 忽略寫入例外
  }
}

/**
 * 決定目前是否應顯示純本機互動體驗沙盒：
 * - `'on'`：使用者明確開啟，一律顯示
 * - `'off'`：使用者已關閉，不顯示
 * - `'auto'`：僅在尚未加入正式好友且動態牆沒有貼文時顯示，加入好友或發文後自動退場
 */
export function shouldShowSandbox(
  pref: SandboxPreference,
  acceptedPeerCount: number,
  realPostCount: number,
): boolean {
  if (pref === 'on') return true;
  if (pref === 'off') return false;
  return acceptedPeerCount === 0 && realPostCount === 0;
}
