import { formatText, getStoredLocale } from './i18n';

/**
 * Android 原生 WebView 與桌面瀏覽器共用橋接層：
 * - 偵測是否運行於獨立手機 App（`HereonAndroid` JS Bridge）。
 * - 提供一鍵分享好友名片（Android 原生分享選單 / Web Share API / 剪貼簿備援）。
 * - 提供相容 WebView 的加密備份檔案下載儲存。
 * - 提供跨平台記憶密碼自動登入，與手機版指紋／人臉辨識快速登入。
 */

interface AndroidBridge {
  isAndroidApp(): boolean;
  shareText(title: string, text: string): void;
  saveFileBase64(filename: string, mimeType: string, base64Data: string): void;
  getBiometricStatus?: () => 'available' | 'none_enrolled' | 'unavailable' | string;
  isBiometricAvailable?: () => boolean;
  hasSavedPassword?: () => boolean;
  isAutoLoginEnabled?: () => boolean;
  isBiometricLoginEnabled?: () => boolean;
  saveCredentials?: (password: string, autoLogin: boolean, biometricEnabled: boolean) => boolean;
  setAuthPreferences?: (autoLogin: boolean, biometricEnabled: boolean) => boolean;
  clearSavedCredentials?: () => void;
  getAutoLoginPassword?: () => string;
  authenticateBiometric?: (requestId: string, title: string, subtitle: string) => void;
  isIgnoringBatteryOptimizations?: () => boolean;
  requestIgnoreBatteryOptimization?: () => boolean;
}

declare global {
  interface Window {
    HereonAndroid?: AndroidBridge;
    __hereonBiometricResult?: (
      requestId: string,
      success: boolean,
      password: string,
      errorMessage: string,
    ) => void;
  }
}

export interface AuthCapabilities {
  isMobileApp: boolean;
  biometricAvailable: boolean;
  biometricStatus: 'available' | 'none_enrolled' | 'unavailable';
  hasSavedPassword: boolean;
  autoLoginEnabled: boolean;
  biometricEnabled: boolean;
}

const DESKTOP_PW_KEY = 'hereon_saved_pw_v1';
const DESKTOP_AUTOLOGIN_KEY = 'hereon_auto_login_v1';
const MANUAL_LOGOUT_SESSION_KEY = 'hereon_manual_logout_v1';

const pendingBiometricRequests = new Map<
  string,
  { resolve: (pw: string) => void; reject: (err: Error) => void }
>();

window.__hereonBiometricResult = (
  requestId: string,
  success: boolean,
  password: string,
  errorMessage: string,
) => {
  const entry = pendingBiometricRequests.get(requestId);
  if (!entry) return;
  pendingBiometricRequests.delete(requestId);
  if (success && password) {
    entry.resolve(password);
  } else {
    entry.reject(
      new Error(errorMessage || formatText(getStoredLocale(), 'bridge.biometricNotPassed')),
    );
  }
};

export function isStandaloneMobileApp(): boolean {
  return Boolean(window.HereonAndroid?.isAndroidApp?.());
}

/** 標記使用者是否剛主動點選登出（避免同一次工作階段登出後立刻又自動登入）。 */
export function markManualLogout(flag: boolean): void {
  try {
    if (flag) {
      sessionStorage.setItem(MANUAL_LOGOUT_SESSION_KEY, '1');
    } else {
      sessionStorage.removeItem(MANUAL_LOGOUT_SESSION_KEY);
    }
  } catch {
    // 忽略儲存例外
  }
}

export function isManualLogout(): boolean {
  try {
    return sessionStorage.getItem(MANUAL_LOGOUT_SESSION_KEY) === '1';
  } catch {
    return false;
  }
}

/** 取得目前裝置之記憶密碼與指紋／人臉辨識可用狀態。 */
export function getAuthCapabilities(): AuthCapabilities {
  const bridge = window.HereonAndroid;
  if (bridge?.isAndroidApp?.()) {
    const rawStatus = bridge.getBiometricStatus?.();
    const biometricStatus: AuthCapabilities['biometricStatus'] =
      rawStatus === 'available' || rawStatus === 'none_enrolled'
        ? rawStatus
        : bridge.isBiometricAvailable?.()
          ? 'available'
          : 'unavailable';
    return {
      isMobileApp: true,
      biometricAvailable: biometricStatus === 'available',
      biometricStatus,
      hasSavedPassword: Boolean(bridge.hasSavedPassword?.()),
      autoLoginEnabled: Boolean(bridge.isAutoLoginEnabled?.()),
      biometricEnabled: Boolean(bridge.isBiometricLoginEnabled?.()),
    };
  }
  let savedPw = '';
  let autoLogin = false;
  try {
    savedPw = localStorage.getItem(DESKTOP_PW_KEY) || '';
    autoLogin = localStorage.getItem(DESKTOP_AUTOLOGIN_KEY) === '1';
  } catch {
    // ignore
  }
  return {
    isMobileApp: false,
    biometricAvailable: false,
    biometricStatus: 'unavailable',
    hasSavedPassword: savedPw.length > 0,
    autoLoginEnabled: autoLogin && savedPw.length > 0,
    biometricEnabled: false,
  };
}

/** 保存登入密碼及自動登入／生物辨識偏好。 */
export function saveLoginCredentials(
  password: string,
  autoLogin: boolean,
  biometricEnabled: boolean,
): boolean {
  const bridge = window.HereonAndroid;
  if (bridge?.isAndroidApp?.() && bridge.saveCredentials) {
    return bridge.saveCredentials(password, autoLogin, biometricEnabled);
  }
  if (!password) return false;
  try {
    localStorage.setItem(DESKTOP_PW_KEY, btoa(unescape(encodeURIComponent(password))));
    localStorage.setItem(DESKTOP_AUTOLOGIN_KEY, autoLogin ? '1' : '0');
    return true;
  } catch {
    return false;
  }
}

/** 在不重新輸入密碼情況下更新自動登入或指紋／人臉開關。 */
export function updateAuthPreferences(
  autoLogin: boolean,
  biometricEnabled: boolean,
): boolean {
  const bridge = window.HereonAndroid;
  if (bridge?.isAndroidApp?.() && bridge.setAuthPreferences) {
    return bridge.setAuthPreferences(autoLogin, biometricEnabled);
  }
  try {
    const hasPw = Boolean(localStorage.getItem(DESKTOP_PW_KEY));
    if (!hasPw) return false;
    localStorage.setItem(DESKTOP_AUTOLOGIN_KEY, autoLogin ? '1' : '0');
    return true;
  } catch {
    return false;
  }
}

/** 清除裝置上記住的密碼與快速登入設定。 */
export function clearLoginCredentials(): void {
  const bridge = window.HereonAndroid;
  if (bridge?.isAndroidApp?.() && bridge.clearSavedCredentials) {
    bridge.clearSavedCredentials();
    return;
  }
  try {
    localStorage.removeItem(DESKTOP_PW_KEY);
    localStorage.removeItem(DESKTOP_AUTOLOGIN_KEY);
  } catch {
    // ignore
  }
}

/** 取得供自動登入使用之密碼（若手機已開啟生物辨識，會回傳空字串要求先過指紋／人臉）。 */
export function getAutoLoginPassword(ignoreAutoFlag = false): string {
  const bridge = window.HereonAndroid;
  if (bridge?.isAndroidApp?.()) {
    if (!ignoreAutoFlag && bridge.getAutoLoginPassword) {
      return bridge.getAutoLoginPassword() || '';
    }
    return '';
  }
  try {
    if (!ignoreAutoFlag && localStorage.getItem(DESKTOP_AUTOLOGIN_KEY) !== '1') {
      return '';
    }
    const raw = localStorage.getItem(DESKTOP_PW_KEY);
    if (!raw) return '';
    return decodeURIComponent(escape(atob(raw)));
  } catch {
    return '';
  }
}

/** 喚起手機原生指紋／人臉辨識驗證並取回已加密保存的登入密碼。 */
export function requestBiometricUnlock(
  title = formatText(getStoredLocale(), 'unlock.bioPromptTitle'),
  subtitle = formatText(getStoredLocale(), 'unlock.bioPromptSubtitle'),
): Promise<string> {
  const bridge = window.HereonAndroid;
  if (!bridge?.isAndroidApp?.() || !bridge.authenticateBiometric) {
    return Promise.reject(
      new Error(formatText(getStoredLocale(), 'bridge.biometricUnavailable')),
    );
  }
  const requestId = `bio-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
  return new Promise<string>((resolve, reject) => {
    pendingBiometricRequests.set(requestId, { resolve, reject });
    try {
      bridge.authenticateBiometric!(requestId, title, subtitle);
    } catch (err) {
      pendingBiometricRequests.delete(requestId);
      reject(
        err instanceof Error
          ? err
          : new Error(formatText(getStoredLocale(), 'bridge.biometricStartFailed')),
      );
    }
  });
}

/**
 * 透過系統原生分享選單送出文字（LINE、訊息、WhatsApp 等），
 * 若不支援原生分享則退回複製至剪貼簿。
 */
export async function shareFriendCard(title: string, text: string): Promise<'shared' | 'copied'> {
  if (window.HereonAndroid?.shareText) {
    window.HereonAndroid.shareText(title, text);
    return 'shared';
  }
  if (navigator.share) {
    try {
      await navigator.share({ title, text });
      return 'shared';
    } catch {
      // 使用者取消或不支援時嘗試複製
    }
  }
  await navigator.clipboard.writeText(text);
  return 'copied';
}

/**
 * 安全儲存二進位檔案：
 * 在 Android WebView 內轉由原生 CreateDocument 對話框保存，桌面與瀏覽器則維持 `<a download>`。
 */
export async function downloadBlobSafely(blob: Blob, filename: string): Promise<void> {
  if (window.HereonAndroid?.saveFileBase64) {
    const buffer = await blob.arrayBuffer();
    const bytes = new Uint8Array(buffer);
    let binary = '';
    const chunkSize = 0x8000;
    for (let i = 0; i < bytes.length; i += chunkSize) {
      binary += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
    }
    const base64 = btoa(binary);
    window.HereonAndroid.saveFileBase64(
      filename,
      blob.type || 'application/octet-stream',
      base64,
    );
    return;
  }

  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
}

/** 檢查 Android 是否已授予電池不受最佳化限制權限（桌面瀏覽器一律回傳 true）。 */
export function isBatteryOptimizationIgnored(): boolean {
  const bridge = window.HereonAndroid;
  if (!bridge?.isAndroidApp?.()) return true;
  return Boolean(bridge.isIgnoringBatteryOptimizations?.());
}

/** 引導開啟 Android「忽略電池最佳化 / 無限制」系統設定，失敗時回傳 false。 */
export function requestBatteryOptimizationExemption(): boolean {
  return Boolean(window.HereonAndroid?.requestIgnoreBatteryOptimization?.());
}
