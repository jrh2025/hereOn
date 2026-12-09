import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  Check,
  ChevronDown,
  ChevronUp,
  Copy,
  Download,
  Fingerprint,
  HelpCircle,
  KeyRound,
  LifeBuoy,
  Lock,
  ShieldCheck,
  Sparkles,
  Trash2,
  Upload,
} from 'lucide-react';
import { api } from '../api';
import {
  clearLoginCredentials,
  downloadBlobSafely,
  getAuthCapabilities,
  getAutoLoginPassword,
  isManualLogout,
  markManualLogout,
  requestBiometricUnlock,
  saveLoginCredentials,
} from '../mobileBridge';
import type { NodeStatus, RecoveryStatus } from '../types';

interface Props {
  hasIdentity: boolean;
  recovery?: RecoveryStatus;
  onUnlocked: (status: NodeStatus) => void;
  onResetIdentity?: (status: NodeStatus) => void;
}

type ScreenMode = 'main' | 'created_recovery' | 'forgot' | 'restore';
type ForgotMethod = 'recovery_key' | 'security_answer' | 'biometric';

const PRESET_QUESTIONS = [
  '我第一隻寵物的名字是？',
  '我最喜歡的一座城市是？',
  '對我最有意義的一個年份或紀念日？',
  '我小時候最常去的地方是？',
];

function buildRecoveryCardText(displayName: string, pubkey: string, recoveryKey: string): string {
  const created = new Date().toLocaleString('zh-TW');
  return [
    '========================================',
    'Hereon 緊急密碼救援卡（請妥善離線保管）',
    '========================================',
    `顯示名稱：${displayName}`,
    `身分公鑰：${pubkey}`,
    `產生時間：${created}`,
    '',
    `緊急救援碼：${recoveryKey}`,
    '',
    '重要說明：',
    '1. Hereon 為完全無伺服器端對端加密平台，沒有中央客服可替你重設密碼。',
    '2. 若日後忘記登入密碼，可在登入畫面點選「忘記密碼」，輸入上方緊急救援碼即可立即重設新密碼並完整保留既有身分、好友與貼文。',
    '3. 請勿將此檔案公開分享給他人；若在設定中重新產生救援碼，本張舊救援卡將立即失效。',
  ].join('\n');
}

export const UnlockScreen: React.FC<Props> = ({
  hasIdentity,
  recovery,
  onUnlocked,
  onResetIdentity,
}) => {
  const [caps, setCaps] = useState(() => getAuthCapabilities());
  const [screenMode, setScreenMode] = useState<ScreenMode>('main');
  const [recoveryInfo, setRecoveryInfo] = useState<RecoveryStatus | undefined>(recovery);

  const [displayName, setDisplayName] = useState('');
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [showInitRecoveryOpts, setShowInitRecoveryOpts] = useState(false);
  const [initHint, setInitHint] = useState('');
  const [initQuestion, setInitQuestion] = useState('');
  const [initAnswer, setInitAnswer] = useState('');

  // 初次註冊完成後暫存，待使用者備份緊急救援碼後再進入動態牆
  const [issuedRecoveryKey, setIssuedRecoveryKey] = useState('');
  const [pendingUnlockedStatus, setPendingUnlockedStatus] = useState<NodeStatus | null>(null);
  const [copiedRecovery, setCopiedRecovery] = useState(false);

  // 忘記密碼救援表單狀態
  const [forgotMethod, setForgotMethod] = useState<ForgotMethod>('recovery_key');
  const [recoveryCodeInput, setRecoveryCodeInput] = useState('');
  const [secAnswerInput, setSecAnswerInput] = useState('');
  const [recoverNewPw, setRecoverNewPw] = useState('');
  const [recoverConfirmPw, setRecoverConfirmPw] = useState('');
  const [showDangerReset, setShowDangerReset] = useState(false);
  const [resetConfirmText, setResetConfirmText] = useState('');

  // 以初始值決定勾選狀態，不再於每次 render 重置，確保使用者勾選立刻保留
  const [rememberPassword, setRememberPassword] = useState<boolean>(() => {
    const initial = getAuthCapabilities();
    return !hasIdentity || initial.autoLoginEnabled || initial.hasSavedPassword;
  });
  const [enableBiometric, setEnableBiometric] = useState<boolean>(() => {
    return getAuthCapabilities().biometricEnabled;
  });

  const [backupFile, setBackupFile] = useState<File | null>(null);
  const [backupPassword, setBackupPassword] = useState('');
  const [loading, setLoading] = useState(false);
  const [autoTrying, setAutoTrying] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const autoAttemptedRef = useRef(false);
  const onUnlockedRef = useRef(onUnlocked);
  useEffect(() => {
    onUnlockedRef.current = onUnlocked;
  }, [onUnlocked]);

  useEffect(() => {
    if (recovery) {
      setRecoveryInfo(recovery);
    }
  }, [recovery]);

  const handleBiometricLogin = useCallback(async () => {
    setError(null);
    setNotice(null);
    setLoading(true);
    try {
      const savedPw = await requestBiometricUnlock(
        'Hereon 指紋／人臉快速登入',
        '請驗證您的指紋或人臉以解鎖空間',
      );
      const next = await api.unlockIdentity(savedPw);
      markManualLogout(false);
      onUnlockedRef.current(next);
    } catch (err) {
      const msg = err instanceof Error ? err.message : '驗證未完成';
      if (msg && !msg.includes('改用密碼') && !msg.includes('取消') && !msg.toLowerCase().includes('cancel')) {
        setError(msg);
      }
    } finally {
      setLoading(false);
    }
  }, []);

  // 僅於進入畫面且 hasIdentity 確定時執行一次自動登入或生物辨識檢查，絕不覆蓋使用者手動勾選狀態
  useEffect(() => {
    if (!hasIdentity || autoAttemptedRef.current || isManualLogout()) {
      return;
    }
    autoAttemptedRef.current = true;
    const freshCaps = getAuthCapabilities();
    setCaps(freshCaps);

    if (freshCaps.biometricEnabled && freshCaps.biometricAvailable && freshCaps.hasSavedPassword) {
      void handleBiometricLogin();
      return;
    }

    if (freshCaps.autoLoginEnabled && freshCaps.hasSavedPassword) {
      const autoPw = getAutoLoginPassword();
      if (autoPw) {
        setAutoTrying(true);
        api
          .unlockIdentity(autoPw)
          .then((next) => {
            markManualLogout(false);
            onUnlockedRef.current(next);
          })
          .catch(() => {
            clearLoginCredentials();
            setCaps(getAuthCapabilities());
            setError('先前記憶的密碼已不適用，請重新輸入密碼登入');
          })
          .finally(() => {
            setAutoTrying(false);
          });
      }
    }
  }, [hasIdentity, handleBiometricLogin]);

  const openForgotMode = async () => {
    setError(null);
    setNotice(null);
    setRecoveryCodeInput('');
    setSecAnswerInput('');
    setRecoverNewPw('');
    setRecoverConfirmPw('');
    setShowDangerReset(false);
    setResetConfirmText('');

    const freshCaps = getAuthCapabilities();
    setCaps(freshCaps);

    let latest = recoveryInfo;
    try {
      latest = await api.getRecoveryStatus();
      setRecoveryInfo(latest);
    } catch {
      // 沿用既有狀態
    }

    if (latest?.has_recovery_key) {
      setForgotMethod('recovery_key');
    } else if (latest?.has_security_question) {
      setForgotMethod('security_answer');
    } else if (freshCaps.isMobileApp && freshCaps.biometricAvailable && freshCaps.hasSavedPassword) {
      setForgotMethod('biometric');
    } else {
      setForgotMethod('recovery_key');
    }
    setScreenMode('forgot');
  };

  const handleInitOrUnlock = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);

    if (!hasIdentity) {
      if (!displayName.trim()) {
        setError('請輸入您的顯示名稱');
        return;
      }
      if (password.length < 4) {
        setError('請設定至少 4 個字元的登入密碼');
        return;
      }
      if (password !== confirmPassword) {
        setError('兩次輸入的密碼不一致');
        return;
      }
      if ((initQuestion.trim() && !initAnswer.trim()) || (!initQuestion.trim() && initAnswer.trim())) {
        setError('若要設定安全提示問題，請同時填寫問題與答案');
        return;
      }
    } else if (!password) {
      setError('請輸入您的登入密碼');
      return;
    }

    setLoading(true);
    try {
      const next = hasIdentity
        ? await api.unlockIdentity(password)
        : await api.initIdentity(displayName.trim(), password, {
            password_hint: initHint.trim() || undefined,
            security_question: initQuestion.trim() || undefined,
            security_answer: initAnswer.trim() || undefined,
          });

      const bioWanted = caps.isMobileApp && caps.biometricAvailable && enableBiometric;
      if (rememberPassword || bioWanted) {
        saveLoginCredentials(password, rememberPassword, bioWanted);
      } else {
        clearLoginCredentials();
      }
      markManualLogout(false);

      if (!hasIdentity && next.recovery_key) {
        setIssuedRecoveryKey(next.recovery_key);
        setPendingUnlockedStatus(next);
        setScreenMode('created_recovery');
      } else {
        onUnlockedRef.current(next);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : '操作失敗');
    } finally {
      setLoading(false);
    }
  };

  const handleRecoverSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);

    if (recoverNewPw.length < 4) {
      setError('新密碼長度至少需 4 個字元');
      return;
    }
    if (recoverNewPw !== recoverConfirmPw) {
      setError('兩次輸入的新密碼不一致');
      return;
    }

    setLoading(true);
    try {
      if (forgotMethod === 'biometric') {
        const oldSavedPw = await requestBiometricUnlock(
          '驗證指紋／人臉以重設密碼',
          '通過生物辨識後將為您變更 Hereon 登入密碼',
        );
        await api.unlockIdentity(oldSavedPw);
        await api.changePassword(oldSavedPw, recoverNewPw);
        saveLoginCredentials(recoverNewPw, caps.autoLoginEnabled, caps.biometricEnabled);
        markManualLogout(false);
        const fresh = await api.getStatus();
        onUnlockedRef.current(fresh);
        return;
      }

      const secret = forgotMethod === 'recovery_key' ? recoveryCodeInput.trim() : secAnswerInput.trim();
      if (!secret) {
        setError(forgotMethod === 'recovery_key' ? '請輸入緊急救援碼' : '請輸入安全問題答案');
        return;
      }

      const next = await api.recoverPassword(forgotMethod, secret, recoverNewPw);
      if (caps.hasSavedPassword) {
        saveLoginCredentials(recoverNewPw, caps.autoLoginEnabled, caps.biometricEnabled);
      }
      markManualLogout(false);
      onUnlockedRef.current(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : '重設密碼失敗');
    } finally {
      setLoading(false);
    }
  };

  const handleResetIdentityConfirm = async () => {
    setError(null);
    if (resetConfirmText.trim() !== 'RESET') {
      setError('請在確認框中完整輸入大寫 RESET');
      return;
    }
    setLoading(true);
    try {
      const fresh = await api.resetLocalIdentity('RESET');
      clearLoginCredentials();
      markManualLogout(false);
      setCaps(getAuthCapabilities());
      setPassword('');
      setConfirmPassword('');
      setDisplayName('');
      setRecoveryInfo(fresh.recovery);
      setScreenMode('main');
      setNotice('已清除舊的本機身分資料，現在可以重新建立全新帳號');
      onResetIdentity?.(fresh);
    } catch (err) {
      setError(err instanceof Error ? err.message : '重置失敗');
    } finally {
      setLoading(false);
    }
  };

  const handleQuickSavedUnlock = async () => {
    const saved = getAutoLoginPassword(true);
    if (!saved) {
      setError('目前沒有可用的已記住密碼，請手動輸入一次密碼');
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const next = await api.unlockIdentity(saved);
      markManualLogout(false);
      onUnlockedRef.current(next);
    } catch (err) {
      clearLoginCredentials();
      setCaps(getAuthCapabilities());
      setError(err instanceof Error ? err.message : '記住的密碼已失效，請重新輸入');
    } finally {
      setLoading(false);
    }
  };

  const handleRestore = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!backupFile) {
      setError('請選擇 .hereon-backup 備份檔案');
      return;
    }
    if (!backupPassword) {
      setError('請輸入備份檔案加密密碼');
      return;
    }
    setLoading(true);
    try {
      const res = await api.restoreBackup(backupFile, backupPassword);
      clearLoginCredentials();
      setNotice(res.message || '備份已還原，請輸入原身分密碼登入');
      setScreenMode('main');
      setTimeout(() => window.location.reload(), 800);
    } catch (err) {
      setError(err instanceof Error ? err.message : '還原備份失敗');
    } finally {
      setLoading(false);
    }
  };

  const canBiometricRecover =
    caps.isMobileApp && caps.biometricAvailable && caps.hasSavedPassword;

  return (
    <div className="min-h-screen flex items-center justify-center p-4 bg-[var(--bg)]">
      <div className="w-full max-w-md rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-6 sm:p-8 shadow-sm">
        <div className="flex items-center gap-3 mb-5">
          <div className="w-12 h-12 rounded-2xl bg-[var(--accent)] text-white flex items-center justify-center shadow-sm">
            <ShieldCheck className="w-7 h-7" />
          </div>
          <div>
            <h1 className="text-2xl font-bold tracking-tight">Hereon</h1>
            <p className="text-xs text-[var(--text-muted)]">
              專屬於你的私人社群空間・免註冊帳號・資料只留在你的裝置上
            </p>
          </div>
        </div>

        {screenMode === 'main' && (
          <div className="mb-6 rounded-2xl bg-[var(--surface-muted)] p-3.5 text-xs leading-relaxed text-[var(--text-muted)] space-y-1">
            <p className="font-semibold text-[var(--text)] flex items-center gap-1.5">
              <Sparkles className="w-3.5 h-3.5 text-[var(--accent)]" />
              打開就能用・不用伺服器、沒有廣告追蹤
            </p>
            <p>
              只要設定一個暱稱與登入密碼，就能安心分享生活貼文、相片影片與私訊好友，所有資料完全由你自己掌握。
            </p>
          </div>
        )}

        {autoTrying && (
          <div className="mb-4 rounded-xl border border-[var(--accent)]/40 bg-[var(--accent)]/10 px-3.5 py-2.5 text-sm text-[var(--accent)] font-medium text-center">
            正在使用已記住的密碼自動登入…
          </div>
        )}

        {error && (
          <div className="mb-4 rounded-xl border border-red-300 bg-red-50 dark:bg-red-950/40 dark:border-red-800 px-3.5 py-2.5 text-sm text-red-700 dark:text-red-300">
            {error}
          </div>
        )}
        {notice && (
          <div className="mb-4 rounded-xl border border-emerald-300 bg-emerald-50 dark:bg-emerald-950/40 px-3.5 py-2.5 text-sm text-emerald-700 dark:text-emerald-300">
            {notice}
          </div>
        )}

        {screenMode === 'created_recovery' && pendingUnlockedStatus && (
          <div className="space-y-4">
            <div className="rounded-2xl border-2 border-amber-400/70 bg-amber-50/70 dark:bg-amber-950/25 p-4 space-y-2.5">
              <div className="flex items-center gap-2 text-amber-800 dark:text-amber-300 font-bold text-sm">
                <LifeBuoy className="w-4 h-4 shrink-0" />
                請務必保存你的「緊急救援碼」
              </div>
              <p className="text-xs text-[var(--text-muted)] leading-relaxed">
                Hereon 沒有中央伺服器可替你重設密碼。若未來忘記登入密碼，只要輸入這組救援碼就能立刻重設新密碼，完整保留你的帳號、好友與貼文！
              </p>
              <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-3 text-center font-mono text-sm font-bold tracking-wider select-all break-all">
                {issuedRecoveryKey}
              </div>
              <div className="grid grid-cols-2 gap-2 pt-1">
                <button
                  type="button"
                  onClick={async () => {
                    try {
                      await navigator.clipboard.writeText(issuedRecoveryKey);
                      setCopiedRecovery(true);
                      setTimeout(() => setCopiedRecovery(false), 2000);
                    } catch {
                      setError('無法自動複製，請長按上方救援碼手動複製');
                    }
                  }}
                  className="flex items-center justify-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] py-2 text-xs font-semibold hover:bg-[var(--surface-muted)] cursor-pointer"
                >
                  {copiedRecovery ? <Check className="w-3.5 h-3.5 text-emerald-600" /> : <Copy className="w-3.5 h-3.5" />}
                  {copiedRecovery ? '已複製！' : '複製救援碼'}
                </button>
                <button
                  type="button"
                  onClick={async () => {
                    const id = pendingUnlockedStatus.identity;
                    const text = buildRecoveryCardText(
                      id?.display_name || displayName,
                      id?.pubkey || '',
                      issuedRecoveryKey,
                    );
                    const blob = new Blob([text], { type: 'text/plain;charset=utf-8' });
                    await downloadBlobSafely(
                      blob,
                      `hereon-recovery-card-${new Date().toISOString().slice(0, 10)}.txt`,
                    );
                  }}
                  className="flex items-center justify-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] py-2 text-xs font-semibold hover:bg-[var(--surface-muted)] cursor-pointer"
                >
                  <Download className="w-3.5 h-3.5" />
                  下載救援卡 (.txt)
                </button>
              </div>
            </div>

            <button
              type="button"
              onClick={() => onUnlockedRef.current(pendingUnlockedStatus)}
              className="w-full rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white font-semibold py-3 text-sm transition cursor-pointer"
            >
              我已妥善保存，進入動態牆
            </button>
          </div>
        )}

        {screenMode === 'main' && (
          <div className="space-y-4">
            {/* 手機版已保存密碼且系統支援生物辨識時的快速按鈕 */}
            {hasIdentity && caps.isMobileApp && caps.biometricAvailable && caps.hasSavedPassword && (
              <button
                type="button"
                disabled={loading || autoTrying}
                onClick={handleBiometricLogin}
                className="w-full flex items-center justify-center gap-2 rounded-2xl border-2 border-[var(--accent)] bg-[var(--accent)]/10 hover:bg-[var(--accent)]/15 text-[var(--accent)] font-bold py-3 text-sm transition cursor-pointer disabled:opacity-60"
              >
                <Fingerprint className="w-5 h-5" />
                使用指紋／人臉辨識快速登入
              </button>
            )}

            {/* 若已有記住密碼，提供一鍵快捷登入與清除選項 */}
            {hasIdentity && caps.hasSavedPassword && !caps.biometricEnabled && (
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  disabled={loading || autoTrying}
                  onClick={handleQuickSavedUnlock}
                  className="flex-1 flex items-center justify-center gap-1.5 rounded-xl bg-emerald-600 hover:bg-emerald-700 text-white font-semibold py-2.5 text-xs transition cursor-pointer disabled:opacity-60"
                >
                  <KeyRound className="w-4 h-4" />
                  使用已記住的密碼快速登入
                </button>
                <button
                  type="button"
                  onClick={() => {
                    clearLoginCredentials();
                    setCaps(getAuthCapabilities());
                    setRememberPassword(false);
                    setEnableBiometric(false);
                    setNotice('已清除裝置上記住的密碼');
                  }}
                  title="清除已記住密碼"
                  className="p-2.5 rounded-xl border border-[var(--border)] text-[var(--text-muted)] hover:text-red-600 hover:bg-red-500/10 cursor-pointer"
                >
                  <Trash2 className="w-4 h-4" />
                </button>
              </div>
            )}

            <form onSubmit={handleInitOrUnlock} className="space-y-4">
              {!hasIdentity && (
                <div>
                  <label className="block text-sm font-medium mb-1.5">
                    幫自己取個暱稱
                  </label>
                  <input
                    type="text"
                    value={displayName}
                    onChange={(e) => setDisplayName(e.target.value)}
                    placeholder="例如：阿明、Mia、花蓮山居筆記"
                    className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-sm outline-none focus:border-[var(--accent)]"
                    autoFocus
                  />
                </div>
              )}

              <div>
                <label className="block text-sm font-medium mb-1.5">
                  {hasIdentity ? '輸入你的登入密碼' : '設定登入密碼（保護你的資料）'}
                </label>
                <div className="relative">
                  <Lock className="w-4 h-4 text-[var(--text-muted)] absolute left-3.5 top-1/2 -translate-y-1/2" />
                  <input
                    type="password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    placeholder="請輸入密碼"
                    className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] pl-10 pr-3.5 py-2.5 text-sm outline-none focus:border-[var(--accent)]"
                    autoFocus={hasIdentity && !caps.biometricEnabled && !caps.hasSavedPassword}
                  />
                </div>
              </div>

              {!hasIdentity && (
                <>
                  <div>
                    <label className="block text-sm font-medium mb-1.5">
                      再次確認密碼
                    </label>
                    <div className="relative">
                      <KeyRound className="w-4 h-4 text-[var(--text-muted)] absolute left-3.5 top-1/2 -translate-y-1/2" />
                      <input
                        type="password"
                        value={confirmPassword}
                        onChange={(e) => setConfirmPassword(e.target.value)}
                        placeholder="請再次輸入相同密碼"
                        className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] pl-10 pr-3.5 py-2.5 text-sm outline-none focus:border-[var(--accent)]"
                      />
                    </div>
                  </div>

                  {/* 選填：密碼提示與安全問題 */}
                  <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] overflow-hidden">
                    <button
                      type="button"
                      onClick={() => setShowInitRecoveryOpts((v) => !v)}
                      className="w-full flex items-center justify-between px-3.5 py-2.5 text-xs font-semibold text-[var(--text-muted)] hover:bg-[var(--surface-muted)] cursor-pointer"
                    >
                      <span className="flex items-center gap-1.5">
                        <LifeBuoy className="w-3.5 h-3.5 text-[var(--accent)]" />
                        選填：設定密碼提示與安全問題（推薦）
                      </span>
                      {showInitRecoveryOpts ? <ChevronUp className="w-4 h-4" /> : <ChevronDown className="w-4 h-4" />}
                    </button>
                    {showInitRecoveryOpts && (
                      <div className="p-3.5 pt-2 border-t border-[var(--border)] space-y-2.5">
                        <p className="text-[11px] text-[var(--text-muted)]">
                          建立帳號後系統會自動產生一組「緊急救援碼」，你也可以額外加上密碼提示或安全問題作為雙重保障。
                        </p>
                        <div>
                          <label className="block text-xs font-medium mb-1">密碼提示（選填）</label>
                          <input
                            type="text"
                            value={initHint}
                            onChange={(e) => setInitHint(e.target.value)}
                            placeholder="例如：常用英文名＋出生年（請勿填入密碼本身）"
                            className="w-full rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-2 text-xs outline-none focus:border-[var(--accent)]"
                          />
                        </div>
                        <div>
                          <label className="block text-xs font-medium mb-1">安全提示問題（選填）</label>
                          <input
                            type="text"
                            value={initQuestion}
                            onChange={(e) => setInitQuestion(e.target.value)}
                            placeholder="自訂問題，或點下方範本帶入"
                            className="w-full rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-2 text-xs outline-none focus:border-[var(--accent)]"
                          />
                          <div className="flex flex-wrap gap-1 mt-1.5">
                            {PRESET_QUESTIONS.map((q) => (
                              <button
                                key={q}
                                type="button"
                                onClick={() => setInitQuestion(q)}
                                className="rounded-lg border border-[var(--border)] px-2 py-0.5 text-[10px] text-[var(--text-muted)] hover:border-[var(--accent)] hover:text-[var(--accent)] cursor-pointer"
                              >
                                {q}
                              </button>
                            ))}
                          </div>
                        </div>
                        {initQuestion.trim().length > 0 && (
                          <div>
                            <label className="block text-xs font-medium mb-1">安全問題答案</label>
                            <input
                              type="text"
                              value={initAnswer}
                              onChange={(e) => setInitAnswer(e.target.value)}
                              placeholder="請輸入問題答案（將加密保護）"
                              className="w-full rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-2 text-xs outline-none focus:border-[var(--accent)]"
                            />
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                </>
              )}

              {/* 記住密碼與手機指紋／人臉選項 */}
              <div className="rounded-2xl bg-[var(--bg)] border border-[var(--border)] p-3 space-y-2.5">
                <label className="flex items-center gap-2.5 text-xs font-medium cursor-pointer select-none">
                  <input
                    type="checkbox"
                    checked={rememberPassword}
                    onChange={(e) => setRememberPassword(e.target.checked)}
                    className="h-4 w-4 accent-[var(--accent)] cursor-pointer shrink-0"
                  />
                  <span>記住密碼（下次開啟不用重新輸入，自動登入）</span>
                </label>

                {caps.isMobileApp && (
                  <div className="pt-2 border-t border-[var(--border)]">
                    <label
                      className={`flex items-center gap-2.5 text-xs font-medium select-none ${
                        caps.biometricAvailable ? 'cursor-pointer' : 'opacity-65 cursor-not-allowed'
                      }`}
                    >
                      <input
                        type="checkbox"
                        disabled={!caps.biometricAvailable}
                        checked={enableBiometric}
                        onChange={(e) => setEnableBiometric(e.target.checked)}
                        className="h-4 w-4 accent-[var(--accent)] cursor-pointer shrink-0"
                      />
                      <span className="flex items-center gap-1">
                        <Fingerprint className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
                        啟用手機指紋／人臉辨識快速登入
                      </span>
                    </label>
                    {caps.biometricStatus === 'none_enrolled' && (
                      <p className="mt-1 pl-6 text-[11px] text-amber-600 dark:text-amber-400">
                        請先在手機系統「設定 → 密碼與安全性」中新增指紋或人臉資料，即可勾選使用。
                      </p>
                    )}
                    {caps.biometricStatus === 'unavailable' && (
                      <p className="mt-1 pl-6 text-[11px] text-[var(--text-muted)]">
                        此手機目前未偵測到可用的指紋或人臉硬體支援。
                      </p>
                    )}
                  </div>
                )}
              </div>

              <button
                type="submit"
                disabled={loading || autoTrying}
                data-testid="unlock-submit-btn"
                className="w-full rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white font-semibold py-3 text-sm transition active:scale-[0.99] disabled:opacity-60 cursor-pointer"
              >
                {loading
                  ? '正在開啟你的專屬空間…'
                  : hasIdentity
                    ? '登入並進入動態牆'
                    : '開始使用 Hereon'}
              </button>

              {hasIdentity && (
                <button
                  type="button"
                  onClick={() => void openForgotMode()}
                  className="w-full flex items-center justify-center gap-1.5 rounded-xl border border-[var(--border)] py-2.5 text-xs font-semibold text-[var(--accent)] hover:bg-[var(--accent)]/8 transition cursor-pointer"
                >
                  <HelpCircle className="w-3.5 h-3.5" />
                  忘記密碼？重設或找回登入權限
                </button>
              )}

              <button
                type="button"
                onClick={() => {
                  setScreenMode('restore');
                  setError(null);
                  setNotice(null);
                }}
                className="w-full flex items-center justify-center gap-2 rounded-xl border border-[var(--border)] py-2.5 text-xs font-medium text-[var(--text-muted)] hover:bg-[var(--surface-muted)] transition cursor-pointer"
              >
                <Upload className="w-3.5 h-3.5" />
                我有備份檔，從舊手機／電腦還原資料
              </button>
            </form>
          </div>
        )}

        {screenMode === 'forgot' && (
          <div className="space-y-4">
            <div className="flex items-center justify-between">
              <button
                type="button"
                onClick={() => {
                  setScreenMode('main');
                  setError(null);
                  setNotice(null);
                }}
                className="inline-flex items-center gap-1 text-xs font-medium text-[var(--text-muted)] hover:text-[var(--text)] cursor-pointer"
              >
                <ArrowLeft className="w-3.5 h-3.5" />
                返回登入
              </button>
              <span className="text-xs font-bold text-[var(--accent)]">忘記密碼救援</span>
            </div>

            {recoveryInfo?.password_hint && (
              <div className="rounded-2xl border border-amber-300/70 bg-amber-50/70 dark:bg-amber-950/30 p-3 text-xs space-y-1">
                <p className="font-semibold text-amber-800 dark:text-amber-300">你先前留下的密碼提示：</p>
                <p className="text-[var(--text)]">{recoveryInfo.password_hint}</p>
              </div>
            )}

            {/* 選擇救援管道頁籤 */}
            <div className="grid grid-cols-2 sm:grid-cols-3 gap-1.5">
              <button
                type="button"
                onClick={() => {
                  setForgotMethod('recovery_key');
                  setError(null);
                }}
                className={`rounded-xl border px-2.5 py-2 text-xs font-semibold transition cursor-pointer ${
                  forgotMethod === 'recovery_key'
                    ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                    : 'border-[var(--border)] text-[var(--text-muted)] hover:bg-[var(--surface-muted)]'
                }`}
              >
                緊急救援碼
              </button>
              <button
                type="button"
                onClick={() => {
                  setForgotMethod('security_answer');
                  setError(null);
                }}
                className={`rounded-xl border px-2.5 py-2 text-xs font-semibold transition cursor-pointer ${
                  forgotMethod === 'security_answer'
                    ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                    : 'border-[var(--border)] text-[var(--text-muted)] hover:bg-[var(--surface-muted)]'
                }`}
              >
                安全問題
              </button>
              {canBiometricRecover && (
                <button
                  type="button"
                  onClick={() => {
                    setForgotMethod('biometric');
                    setError(null);
                  }}
                  className={`col-span-2 sm:col-span-1 rounded-xl border px-2.5 py-2 text-xs font-semibold transition cursor-pointer ${
                    forgotMethod === 'biometric'
                      ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                      : 'border-[var(--border)] text-[var(--text-muted)] hover:bg-[var(--surface-muted)]'
                  }`}
                >
                  指紋／人臉
                </button>
              )}
            </div>

            <form onSubmit={handleRecoverSubmit} className="space-y-3">
              {forgotMethod === 'recovery_key' && (
                recoveryInfo?.has_recovery_key ? (
                  <div>
                    <label className="block text-xs font-medium mb-1">
                      輸入建立帳號時保存的緊急救援碼（HRN1-...）
                    </label>
                    <input
                      type="text"
                      value={recoveryCodeInput}
                      onChange={(e) => setRecoveryCodeInput(e.target.value)}
                      placeholder="HRN1-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX"
                      className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-xs font-mono uppercase outline-none focus:border-[var(--accent)]"
                    />
                  </div>
                ) : (
                  <div className="rounded-xl bg-[var(--surface-muted)] p-3 text-xs text-[var(--text-muted)]">
                    此帳號尚未建立緊急救援碼（可能是舊版本建立的帳號）。請嘗試「安全問題」、備份還原，或下方重新開始。
                  </div>
                )
              )}

              {forgotMethod === 'security_answer' && (
                recoveryInfo?.has_security_question ? (
                  <div className="space-y-2">
                    <div className="rounded-xl bg-[var(--surface-muted)] p-3 text-xs">
                      <span className="text-[var(--text-muted)] block mb-0.5">安全提示問題：</span>
                      <span className="font-semibold text-[var(--text)]">{recoveryInfo.security_question}</span>
                    </div>
                    <input
                      type="text"
                      value={secAnswerInput}
                      onChange={(e) => setSecAnswerInput(e.target.value)}
                      placeholder="輸入你的問題答案"
                      className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-sm outline-none focus:border-[var(--accent)]"
                    />
                  </div>
                ) : (
                  <div className="rounded-xl bg-[var(--surface-muted)] p-3 text-xs text-[var(--text-muted)]">
                    此帳號尚未設定安全提示問題，請切換其他救援方式。
                  </div>
                )
              )}

              {forgotMethod === 'biometric' && canBiometricRecover && (
                <div className="rounded-xl bg-[var(--accent)]/10 border border-[var(--accent)]/30 p-3 text-xs text-[var(--text)]">
                  設定下方新密碼後點擊按鈕，系統將喚起手機指紋／人臉辨識驗證身分並為你更新登入密碼。
                </div>
              )}

              {((forgotMethod === 'recovery_key' && recoveryInfo?.has_recovery_key) ||
                (forgotMethod === 'security_answer' && recoveryInfo?.has_security_question) ||
                (forgotMethod === 'biometric' && canBiometricRecover)) && (
                <>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    <input
                      type="password"
                      value={recoverNewPw}
                      onChange={(e) => setRecoverNewPw(e.target.value)}
                      placeholder="設定新登入密碼（至少 4 字元）"
                      className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3 py-2.5 text-xs outline-none focus:border-[var(--accent)]"
                    />
                    <input
                      type="password"
                      value={recoverConfirmPw}
                      onChange={(e) => setRecoverConfirmPw(e.target.value)}
                      placeholder="再次確認新密碼"
                      className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3 py-2.5 text-xs outline-none focus:border-[var(--accent)]"
                    />
                  </div>
                  <button
                    type="submit"
                    disabled={loading}
                    className="w-full rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white font-semibold py-2.5 text-sm transition cursor-pointer disabled:opacity-60"
                  >
                    {loading
                      ? '正在驗證並重設密碼…'
                      : forgotMethod === 'biometric'
                        ? '驗證指紋／人臉並重設密碼'
                        : '驗證並重設密碼登入'}
                  </button>
                </>
              )}
            </form>

            <button
              type="button"
              onClick={() => {
                setScreenMode('restore');
                setError(null);
              }}
              className="w-full flex items-center justify-center gap-1.5 rounded-xl border border-[var(--border)] py-2 text-xs font-medium text-[var(--text-muted)] hover:bg-[var(--surface-muted)] cursor-pointer"
            >
              <Upload className="w-3.5 h-3.5" />
              我有 .hereon-backup 備份檔，改用備份還原
            </button>

            {/* 最後手段：無任何救援方式時安全重置本機空間 */}
            <div className="rounded-2xl border border-red-300/70 dark:border-red-900/70 bg-red-50/40 dark:bg-red-950/20 overflow-hidden">
              <button
                type="button"
                onClick={() => setShowDangerReset((v) => !v)}
                className="w-full flex items-center justify-between px-3.5 py-2.5 text-xs font-semibold text-red-600 dark:text-red-400 cursor-pointer"
              >
                <span className="flex items-center gap-1.5">
                  <AlertTriangle className="w-3.5 h-3.5" />
                  以上皆已遺失？清除本機資料重新開始
                </span>
                {showDangerReset ? <ChevronUp className="w-4 h-4" /> : <ChevronDown className="w-4 h-4" />}
              </button>
              {showDangerReset && (
                <div className="p-3.5 pt-2 border-t border-red-200 dark:border-red-900/50 space-y-2.5">
                  <p className="text-[11px] leading-relaxed text-[var(--text-muted)]">
                    由於 Hereon 採用完全無伺服器端對端加密，若未曾保存「緊急救援碼」、「安全問題」或「加密備份檔」，系統無法從任何雲端伺服器取回原私鑰。若要重新啟用此裝置，可清除本機舊資料並建立全新身分（既有貼文、私訊與好友名單將永久移除）。
                  </p>
                  <input
                    type="text"
                    value={resetConfirmText}
                    onChange={(e) => setResetConfirmText(e.target.value)}
                    placeholder="請輸入大寫 RESET 以確認清除"
                    className="w-full rounded-xl border border-red-300 dark:border-red-800 bg-[var(--surface)] px-3 py-2 text-xs font-mono outline-none"
                  />
                  <button
                    type="button"
                    disabled={loading || resetConfirmText.trim() !== 'RESET'}
                    onClick={handleResetIdentityConfirm}
                    className="w-full rounded-xl bg-red-600 hover:bg-red-700 text-white font-semibold py-2 text-xs cursor-pointer disabled:opacity-45"
                  >
                    {loading ? '清除中…' : '確認清除本機資料並重新建立帳號'}
                  </button>
                </div>
              )}
            </div>
          </div>
        )}

        {screenMode === 'restore' && (
          <form onSubmit={handleRestore} className="space-y-4">
            <div>
              <label className="block text-sm font-medium mb-1.5">
                選擇 .hereon-backup 備份檔案
              </label>
              <input
                type="file"
                accept=".hereon-backup"
                onChange={(e) => setBackupFile(e.target.files?.[0] || null)}
                className="w-full text-sm file:mr-3 file:rounded-lg file:border-0 file:bg-[var(--surface-muted)] file:px-3 file:py-2 file:text-xs file:font-medium"
              />
            </div>
            <div>
              <label className="block text-sm font-medium mb-1.5">
                備份檔案解密密碼
              </label>
              <input
                type="password"
                value={backupPassword}
                onChange={(e) => setBackupPassword(e.target.value)}
                placeholder="匯出備份時設定的密碼"
                className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-sm outline-none focus:border-[var(--accent)]"
              />
            </div>
            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => setScreenMode('main')}
                className="flex-1 rounded-xl border border-[var(--border)] py-2.5 text-sm font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
              >
                返回
              </button>
              <button
                type="submit"
                disabled={loading}
                className="flex-1 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white font-semibold py-2.5 text-sm cursor-pointer disabled:opacity-60"
              >
                {loading ? '還原中…' : '驗證並還原'}
              </button>
            </div>
          </form>
        )}
      </div>
    </div>
  );
};
